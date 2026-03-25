use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use crossterm::{
    cursor::{MoveToColumn, MoveUp},
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    terminal::{disable_raw_mode, enable_raw_mode, Clear, ClearType},
    execute,
};
use dotenv::dotenv;
use rand::Rng;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

const DATA_FILE: &str = "quiz_data.json";

#[derive(Serialize, Deserialize)]
struct QuizData {
    categories: HashMap<String, Vec<(String, String)>>,
}

impl QuizData {
    fn new() -> Self {
        QuizData {
            categories: HashMap::new(),
        }
    }

    fn load() -> Self {
        if Path::new(DATA_FILE).exists() {
            match fs::read_to_string(DATA_FILE) {
                Ok(content) => {
                    match serde_json::from_str(&content) {
                        Ok(data) => {
                            println!("Loaded existing quiz data from {}", DATA_FILE);
                            return data;
                        }
                        Err(e) => println!("Error parsing {}: {}", DATA_FILE, e),
                    }
                }
                Err(e) => println!("Error reading {}: {}", DATA_FILE, e),
            }
        }
        println!("Creating new quiz data...");
        QuizData::new()
    }

    fn save(&self) -> io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        fs::write(DATA_FILE, json)?;
        println!("Saved to {}", DATA_FILE);
        Ok(())
    }

    // Find category name case-insensitively, returns the actual stored name
    fn find_category_name(&self, input: &str) -> Option<String> {
        let input_lower = input.to_lowercase();
        self.categories.keys()
            .find(|key| key.to_lowercase() == input_lower)
            .map(|s| s.clone())
    }

    // Check if category exists (case-insensitive)
    fn has_category(&self, input: &str) -> bool {
        self.find_category_name(input).is_some()
    }

    // Get category questions (case-insensitive)
    fn get_category(&self, input: &str) -> Option<&Vec<(String, String)>> {
        self.find_category_name(input)
            .and_then(|name| self.categories.get(&name))
    }

    // Get mutable category questions (case-insensitive)
    fn get_category_mut(&mut self, input: &str) -> Option<&mut Vec<(String, String)>> {
        self.find_category_name(input)
            .and_then(move |name| self.categories.get_mut(&name))
    }
}

#[derive(Serialize)]
struct GroqRequest {
    model: String,
    messages: Vec<Message>,
    temperature: f32,
}

#[derive(Serialize, Deserialize)]
struct Message {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct GroqResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
}

fn check_answer_with_groq(
    client: &reqwest::blocking::Client,
    question: &str,
    answer: &str,
    user_answer: &str,
    api_key: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    let prompt = format!(
        "Question: {}\n\nCorrect answer: {}\n\nUser's answer: {}\n\nIs the user's answer semantically correct? Does it convey the same meaning as the correct answer, even if worded differently? Respond with ONLY 'YES' or 'NO'.",
        question, answer, user_answer
    );

    let request_body = GroqRequest {
        model: "llama-3.3-70b-versatile".to_string(),
        messages: vec![
            Message {
                role: "system".to_string(),
                content: "You are a precise grading assistant. Judge answers with extreme academic strictness. Only respond with 'YES' or 'NO'. ".to_string(),
            },
            Message {
                role: "user".to_string(),
                content: prompt,
            },
        ],
        temperature: 0.1,
    };

    let response = client
        .post("https://api.groq.com/openai/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", api_key))
        .header("Content-Type", "application/json")
        .json(&request_body)
        .send()?;

    let groq_response: GroqResponse = response.json()?;

    let answer = groq_response
        .choices
        .first()
        .ok_or("No response from API")?
        .message
        .content
        .trim()
        .to_uppercase();

    Ok(answer.contains("YES"))
}

struct RawModeGuard;
impl RawModeGuard {
    fn new() -> io::Result<Self> {
        enable_raw_mode()?;
        Ok(Self)
    }
}
impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
    }
}

fn read_input(prompt: &str) -> io::Result<String> {
    let mut stdout = io::stdout();
    print!("{prompt}");
    stdout.flush()?;

    let _guard = RawModeGuard::new()?;
    let mut buffer = String::new();

    fn count_displayed_lines(prompt: &str, s: &str) -> usize {
        let term_width = crossterm::terminal::size().map(|(w, _)| w as usize).unwrap_or(80);

        let first_line_content = format!("{}{}", prompt, s.split('\n').next().unwrap_or(""));
        let first_line_count = (first_line_content.len() + term_width - 1) / term_width;

        let mut total_lines = first_line_count;
        for line in s.split('\n').skip(1) {
            let line_count = if line.is_empty() {
                1
            } else {
                (line.len() + term_width - 1) / term_width
            };
            total_lines += line_count;
        }

        total_lines.max(1)
    }

    fn full_redraw(
        stdout: &mut io::Stdout,
        prompt: &str,
        buf: &str,
        prev_displayed_lines: usize,
    ) -> io::Result<()> {
        execute!(stdout, MoveToColumn(0))?;
        if prev_displayed_lines > 1 {
            execute!(stdout, MoveUp((prev_displayed_lines - 1) as u16))?;
        }
       
        execute!(stdout, Clear(ClearType::FromCursorDown))?;

        print!("{prompt}");
        for (i, line) in buf.split('\n').enumerate() {
            if i > 0 {
                print!("\r\n");
            }
            print!("{line}");
        }
        stdout.flush()
    }

    let mut last_displayed_lines: usize = 1;

    loop {
        match event::read()? {
            Event::Key(KeyEvent {
                code,
                modifiers,
                kind: KeyEventKind::Press,
                ..
            }) => match code {
                KeyCode::Char(c) => {
                    buffer.push(c);

                    if buffer.ends_with("newline") {
                        for _ in 0..7 {
                            buffer.pop();
                        }
                        buffer.push('\n');
                        full_redraw(&mut stdout, prompt, &buffer, last_displayed_lines)?;
                    } else {
                        print!("{c}");
                        stdout.flush()?;
                    }

                    last_displayed_lines = count_displayed_lines(prompt, &buffer);
                }
                KeyCode::Backspace => {
                    if buffer.pop().is_some() {
                        full_redraw(&mut stdout, prompt, &buffer, last_displayed_lines)?;
                        last_displayed_lines = count_displayed_lines(prompt, &buffer);
                    }
                }
                KeyCode::Enter => {
                    if modifiers.contains(KeyModifiers::SHIFT) {
                        buffer.push('\n');
                        print!("\r\n");
                        stdout.flush()?;
                        last_displayed_lines = count_displayed_lines(prompt, &buffer);
                    } else {
                        print!("\r\n");
                        stdout.flush()?;
                        return Ok(buffer.trim_end_matches('\r').to_string());
                    }
                }
                KeyCode::Esc => {
                    return Ok(buffer);
                }
                _ => {}
            },
            _ => {}
        }
    }
}
                  

fn read_line(prompt: &str) -> io::Result<String> {
    print!("{}", prompt);
    io::stdout().flush()?;
    let mut buffer = String::new();
    io::stdin().read_line(&mut buffer)?;
    Ok(buffer.trim().to_string())
}

fn wait_for_enter_and_clear() {
    let mut stdout = io::stdout();
    println!("\nPress Enter to continue...");
    let _ = stdout.flush();

    let mut buffer = String::new();
    let _ = io::stdin().read_line(&mut buffer);

    print!("\x1B[2J\x1B[H");
    let _ = stdout.flush();
}

fn display_categories(data: &QuizData) {
    println!("\nAvailable Categories:");
    println!("═══════════════════════════════");
    
    if data.categories.is_empty() {
        println!("  (No categories yet)");
    } else {
        for (name, questions) in &data.categories {
            println!("  • {} ({} questions)", name, questions.len());
        }
    }
    println!("═══════════════════════════════");
}

fn add_questions_to_category(data: &mut QuizData) -> io::Result<()> {
    display_categories(data);
    
    println!("\nEnter category name (or type 'cancel' to go back):");
    let category_input = read_line("Category: ")?;
    
    if category_input == "cancel" {
        return Ok(());
    }

    if category_input.is_empty() {
        println!("Category name cannot be empty.");
        wait_for_enter_and_clear();
        return Ok(());
    }

    // Find existing category or use the input as new category name
    let category = if let Some(existing_name) = data.find_category_name(&category_input) {
        println!("Found existing category: {}", existing_name);
        existing_name
    } else {
        println!("Creating new category: {}", category_input);
        category_input.clone()
    };

    let questions = data.categories.entry(category.clone()).or_insert_with(Vec::new);
    let initial_count = questions.len();

    println!("\n-----------------------------------------");
    println!(" Adding questions to category: {}", category);
    println!(" Enter 'done' when finished.");
    println!(" Type 'newline' for line breaks.");
    println!("-----------------------------------------");

    loop {
        println!("\nEnter your question:");
        let question = read_input("Q: ")?;

        if question == "done" {
            break;
        }

        if question.is_empty() {
            continue;
        }

        let answer = read_input("Enter your answer: ")?;

        if answer.is_empty() {
            println!("Answer cannot be empty. Question not added.");
            continue;
        }

        questions.push((question, answer));
        println!("Added as Question #{}! Total in '{}': {}", questions.len(), category, questions.len());
    }

    let added = questions.len() - initial_count;
    println!("\nAdded {} new question(s) to '{}'", added, category);
    
    data.save()?;
    Ok(())
}

fn view_and_edit_questions(data: &mut QuizData) -> io::Result<()> {
    loop {
        display_categories(data);
        
        if data.categories.is_empty() {
            println!("\nNo categories available.");
            wait_for_enter_and_clear();
            return Ok(());
        }

        println!("\nEnter category name to view/edit (or 'cancel' to go back):");
        let category_input = read_line("Category: ")?;
        
        if category_input == "cancel" {
            return Ok(());
        }

        if let Some(category) = data.find_category_name(&category_input) {
            // Category found, proceed to edit menu
            edit_category_questions(data, &category)?;
            break;
        } else {
            println!("Error: Category '{}' not found.", category_input);
            println!("Please enter an exact category name from the list above (case insensitive).");
            wait_for_enter_and_clear();
            continue; // Loop back to show categories again
        }
    }

    Ok(())
}

fn edit_category_questions(data: &mut QuizData, category: &str) -> io::Result<()> {
    loop {
        print!("\x1B[2J\x1B[H"); // Clear screen
        
        let questions = data.categories.get(category).unwrap();
        
        println!("\n╔════════════════════════════════════╗");
        println!("║  Category: {:<24}║", category);
        println!("╚════════════════════════════════════╝\n");

        if questions.is_empty() {
            println!("  (No questions in this category)");
        } else {
            for (idx, (q, a)) in questions.iter().enumerate() {
                println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
                println!("Question #{}", idx + 1);
                println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
                println!("Q: {}", q);
                println!("A: {}", a);
                println!();
            }
        }

        println!("\n─────────────────────────────────────");
        println!("Options:");
        println!("  • Enter a number to edit that question");
        println!("  • Type 'delete <number>' to delete a question");
        println!("  • Type 'back' to return to main menu");
        println!("─────────────────────────────────────");
        
        let input = read_line("\nYour choice: ")?;
        
        if input == "back" {
            break;
        }

        // Check for delete command
        if input.starts_with("delete ") {
            let num_str = input.trim_start_matches("delete ").trim();
            if let Ok(num) = num_str.parse::<usize>() {
                let questions = data.categories.get(category).unwrap();
                if num > 0 && num <= questions.len() {
                    let questions = data.categories.get_mut(category).unwrap();
                    let (q, _) = questions.remove(num - 1);
                    println!("Deleted question #{}: {}", num, q);
                    data.save()?;
                    wait_for_enter_and_clear();
                } else {
                    println!("Invalid question number. Must be between 1 and {}", questions.len());
                    wait_for_enter_and_clear();
                }
            } else {
                println!("Invalid number format.");
                wait_for_enter_and_clear();
            }
            continue;
        }

        // Try to parse as question number to edit
        if let Ok(num) = input.parse::<usize>() {
            let questions = data.categories.get(category).unwrap();
            if num > 0 && num <= questions.len() {
                println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
                println!("Editing Question #{}", num);
                println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
                
                let questions = data.categories.get_mut(category).unwrap();
                let (old_q, old_a) = &questions[num - 1];
                
                println!("\nCurrent Question: {}", old_q);
                println!("Current Answer: {}", old_a);
                println!("\n(Press Enter to keep current value, or type new value)");
                println!("(Type 'newline' for line breaks)");
                
                let new_q = read_input("\nNew Question: ")?;
                let new_question = if new_q.trim().is_empty() {
                    old_q.clone()
                } else {
                    new_q
                };
                
                let new_a = read_input("\nNew Answer: ")?;
                let new_answer = if new_a.trim().is_empty() {
                    old_a.clone()
                } else {
                    new_a
                };
                
                questions[num - 1] = (new_question, new_answer);
                println!("\nUpdated question #{}!", num);
                data.save()?;
                wait_for_enter_and_clear();
            } else {
                println!("Invalid question number. Must be between 1 and {}", questions.len());
                wait_for_enter_and_clear();
            }
        } else {
            println!("Invalid input. Enter a number, 'delete <number>', or 'back'.");
            wait_for_enter_and_clear();
        }
    }

    Ok(())
}

fn select_category_for_quiz(data: &QuizData) -> Option<(String, Vec<(String, String)>)> {
    if data.categories.is_empty() {
        println!("\nNo categories available. Please add questions first.");
        wait_for_enter_and_clear();
        return None;
    }

    // If only one category exists, automatically select it
    if data.categories.len() == 1 {
        let (category_name, questions) = data.categories.iter().next().unwrap();
        println!("\nAuto-selecting only category: {}", category_name);
        return Some((category_name.clone(), questions.clone()));
    }

    // Multiple categories - show selection menu
    loop {
        display_categories(data);

        println!("\nEnter category name to practice (or 'all' for all categories, 'cancel' to go back):");
        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() {
            return None;
        }
        
        let choice = input.trim();
        
        if choice == "cancel" {
            return None;
        }  

        if choice.to_lowercase() == "all" {
            // Combine all questions from all categories
            let mut all_questions = Vec::new();
            for questions in data.categories.values() {
                all_questions.extend(questions.clone());
            }
            return Some(("All Categories".to_string(), all_questions));
        }

        if let Some(category_name) = data.find_category_name(choice) {
            let questions = data.categories.get(&category_name).unwrap();
            return Some((category_name.clone(), questions.clone()));
        } else {
            println!("Error: Category '{}' not found.", choice);
            println!("Please enter an exact category name from the list above (case insensitive), or type 'all' or 'cancel'.");
            wait_for_enter_and_clear();
            // Loop continues to show categories again
        }
    }
}

fn run_quiz(data: &QuizData, api_key: &str) -> io::Result<()> {
    let (category_name, arr) = match select_category_for_quiz(data) {
        Some(result) => result,
        None => return Ok(()),
    };

    if arr.is_empty() {
        println!("\nNo questions available in this category.");
        wait_for_enter_and_clear();
        return Ok(());
    }

    println!("\nStarting quiz for: {}", category_name);
    println!("Total questions: {}\n", arr.len());
    
    let client = reqwest::blocking::Client::new();

    let mut question_order: Vec<usize> = (0..arr.len()).collect();
    question_order.shuffle(&mut rand::thread_rng());
    let mut current_position = 0;

    loop {
        if current_position >= question_order.len() {
            println!("\nAll questions completed! Reshuffling...\n");
            question_order.shuffle(&mut rand::thread_rng());
            current_position = 0;
        }

        let index = question_order[current_position];
        current_position += 1;

        let (question, answer) = &arr[index];

        println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("Question {}/{}", current_position, arr.len());
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("{}", question);
        println!();

        let user_answer = read_input("Your answer (or type 'quit' to exit): ")?;

        if user_answer.trim() == "quit" {
            break;
        }

        println!("Checking...");
        match check_answer_with_groq(&client, question, answer, user_answer.trim(), api_key) {
            Ok(is_correct) => {
                if is_correct {
                    println!("Correct! Your answer is semantically accurate.");
                } else {
                    println!("Incorrect. Expected answer:\n{}", answer);
                }
            }
            Err(e) => {
                println!("Error checking answer: {}", e);
                println!("Falling back to exact match...");
                if user_answer.trim() == answer {
                    println!("Correct!");
                } else {
                    println!("Wrong! The answer was:\n{}", answer);
                }
            }
        }

        wait_for_enter_and_clear();
    }

    Ok(())
}

fn main_menu(data: &mut QuizData, api_key: &str) -> io::Result<bool> {
    println!("_____ __            __            ____            __    __     ");
    println!("/ ___// /___  ______/ /_  __      / __ )__  ______/ /___/ /_  __");
    println!("\\__ \\/ __/ / / / __  / / / /_____/ __  / / / / __  / __  / / / /");
    println!("___/ / /_/ /_/ / /_/ / /_/ /_____/ /_/ / /_/ / /_/ / /_/ / /_/ / ");
    println!("/____/\\__/\\__,_/\\__,_/\\__, /     /_____/\\__,_/\\__,_/\\__,_/\\__, /  ");
    println!("                    /____/                              /____/   ");
    println!("\n1. Add Questions");
    println!("2. View/Edit Questions");
    println!("3. Start Quiz");
    println!("4. View Categories");
    println!("5. Exit");
    println!("\nChoice: ");

    let mut choice = String::new();
    io::stdin().read_line(&mut choice)?;

    match choice.trim() {
        "1" => {
            add_questions_to_category(data)?;
        }
        "2" => {
            view_and_edit_questions(data)?;
        }
        "3" => {
            run_quiz(data, api_key)?;
        }
        "4" => {
            display_categories(data);
            wait_for_enter_and_clear();
        }
        "5" => {
            println!("\nGoodbye!");
            return Ok(false);
        }
        _ => {
            println!("Invalid choice. Please try again.");
        }
    }

    Ok(true)
}

fn main() {
    dotenv().ok();

    let api_key = env::var("GROQ_API_KEY")
        .expect("GROQ_API_KEY must be set in .env file");

    let mut data = QuizData::load();

    loop {
        match main_menu(&mut data, &api_key) {
            Ok(true) => continue,
            Ok(false) => break,
            Err(e) => {
                println!("Error: {}", e);
                break;
            }
        }
    }
}