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
                            println!("✓ Loaded existing quiz data from {}", DATA_FILE);
                            return data;
                        }
                        Err(e) => println!("⚠ Error parsing {}: {}", DATA_FILE, e),
                    }
                }
                Err(e) => println!("⚠ Error reading {}: {}", DATA_FILE, e),
            }
        }
        println!("Creating new quiz data...");
        QuizData::new()
    }

    fn save(&self) -> io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        fs::write(DATA_FILE, json)?;
        println!("✓ Saved to {}", DATA_FILE);
        Ok(())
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

    fn count_lines(s: &str) -> usize {
        if s.is_empty() {
            1
        } else {
            s.chars().filter(|&c| c == '\n').count() + 1
        }
    }

    fn full_redraw(stdout: &mut io::Stdout, prompt: &str, buf: &str, prev_line_count: usize) -> io::Result<()> {
        if prev_line_count > 1 {
            execute!(stdout, MoveUp((prev_line_count - 1) as u16))?;
        }
        execute!(stdout, MoveToColumn(0), Clear(ClearType::FromCursorDown))?;
        print!("{prompt}");
        for (i, line) in buf.split('\n').enumerate() {
            if i > 0 {
                print!("\r\n");
            }
            print!("{line}");
        }
        stdout.flush()
    }

    let mut prev_line_count: usize = 1;

    loop {
        match event::read()? {
            Event::Key(KeyEvent {
                code,
                modifiers,
                kind: KeyEventKind::Press,
                ..
            }) => {
                match code {
                    KeyCode::Char(c) => {
                        buffer.push(c);

                        if buffer.ends_with("newline") {
                            for _ in 0..7 {
                                buffer.pop();
                            }
                            buffer.push('\n');
                            full_redraw(&mut stdout, prompt, &buffer, prev_line_count)?;
                            prev_line_count = count_lines(&buffer);
                        } else {
                            print!("{c}");
                            stdout.flush()?;
                        }
                    }
                    KeyCode::Backspace => {
                        if buffer.pop().is_some() {
                            full_redraw(&mut stdout, prompt, &buffer, prev_line_count)?;
                            prev_line_count = count_lines(&buffer);
                        }
                    }
                    KeyCode::Enter => {
                        if modifiers.contains(KeyModifiers::SHIFT) {
                            buffer.push('\n');
                            print!("\r\n");
                            stdout.flush()?;
                            prev_line_count = count_lines(&buffer);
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
                }
            }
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
    println!("\n📚 Available Categories:");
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
    let category = read_line("Category: ")?;
    
    if category == "cancel" {
        return Ok(());
    }

    if category.is_empty() {
        println!("⚠ Category name cannot be empty.");
        return Ok(());
    }

    let questions = data.categories.entry(category.clone()).or_insert_with(Vec::new);
    let initial_count = questions.len();

    println!("\n-----------------------------------------");
    println!(" Adding questions to category: {}", category);
    println!(" Enter 'done' when finished.");
    println!("-----------------------------------------");

    loop {
        println!("\nEnter your question:");
        let question = read_line("Q: ")?;

        if question == "done" {
            break;
        }

        if question.is_empty() {
            continue;
        }

        let answer = read_input("Enter your answer: ")?;

        if answer.is_empty() {
            println!("⚠ Answer cannot be empty. Question not added.");
            continue;
        }

        questions.push((question, answer));
        println!("✓ Added! Total in '{}': {}", category, questions.len());
    }

    let added = questions.len() - initial_count;
    println!("\n✓ Added {} new question(s) to '{}'", added, category);
    
    data.save()?;
    Ok(())
}

fn select_category_for_quiz(data: &QuizData) -> Option<(String, Vec<(String, String)>)> {
    display_categories(data);

    if data.categories.is_empty() {
        println!("\n⚠ No categories available. Please add questions first.");
        return None;
    }

    println!("\nEnter category name to practice (or 'all' for all categories, 'cancel' to go back):");
    let mut input = String::new();
    if io::stdin().read_line(&mut input).is_err() {
        return None;
    }
    
    let choice = input.trim();
    
    if choice == "cancel" {
        return None;
    }

    if choice == "all" {
        // Combine all questions from all categories
        let mut all_questions = Vec::new();
        for questions in data.categories.values() {
            all_questions.extend(questions.clone());
        }
        return Some(("All Categories".to_string(), all_questions));
    }

    data.categories.get(choice)
        .map(|questions| (choice.to_string(), questions.clone()))
}

fn run_quiz(data: &QuizData, api_key: &str) -> io::Result<()> {
    let (category_name, arr) = match select_category_for_quiz(data) {
        Some(result) => result,
        None => return Ok(()),
    };

    if arr.is_empty() {
        println!("\n⚠ No questions available in this category.");
        return Ok(());
    }

    println!("\n🎯 Starting quiz for: {}", category_name);
    println!("📊 Total questions: {}\n", arr.len());
    
    let client = reqwest::blocking::Client::new();

    let mut question_order: Vec<usize> = (0..arr.len()).collect();
    question_order.shuffle(&mut rand::thread_rng());
    let mut current_position = 0;

    loop {
        if current_position >= question_order.len() {
            println!("\n🔄 All questions completed! Reshuffling...\n");
            question_order.shuffle(&mut rand::thread_rng());
            current_position = 0;
        }

        let index = question_order[current_position];
        current_position += 1;

        let (question, answer) = &arr[index];

        println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("📝 Question {}/{}", current_position, arr.len());
        println!("━━━━━━━━���━━━━━━━━━━━━━━━━━━━━━");
        println!("{}", question);
        println!();

        let user_answer = read_input("Your answer (or type 'quit' to exit): ")?;

        if user_answer.trim() == "quit" {
            break;
        }

        println!("⏳ Checking...");
        match check_answer_with_groq(&client, question, answer, user_answer.trim(), api_key) {
            Ok(is_correct) => {
                if is_correct {
                    println!("✅ Correct! Your answer is semantically accurate.");
                } else {
                    println!("❌ Incorrect. Expected answer:\n{}", answer);
                }
            }
            Err(e) => {
                println!("⚠ Error checking answer: {}", e);
                println!("Falling back to exact match...");
                if user_answer.trim() == answer {
                    println!("✅ Correct!");
                } else {
                    println!("❌ Wrong! The answer was:\n{}", answer);
                }
            }
        }

        wait_for_enter_and_clear();
    }

    Ok(())
}

fn main_menu(data: &mut QuizData, api_key: &str) -> io::Result<bool> {
    println!("\n╔════════════════════════════════════╗");
    println!("║     GROQ QUIZ ASSISTANT            ║");
    println!("╚════════════════════════════════════╝");
    println!("\n1. Add/Edit Questions");
    println!("2. Start Quiz");
    println!("3. View Categories");
    println!("4. Exit");
    println!("\nChoice: ");

    let mut choice = String::new();
    io::stdin().read_line(&mut choice)?;

    match choice.trim() {
        "1" => {
            add_questions_to_category(data)?;
        }
        "2" => {
            run_quiz(data, api_key)?;
        }
        "3" => {
            display_categories(data);
            wait_for_enter_and_clear();
        }
        "4" => {
            println!("\n👋 Goodbye!");
            return Ok(false);
        }
        _ => {
            println!("⚠ Invalid choice. Please try again.");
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