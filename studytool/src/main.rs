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

#[derive(Serialize, Deserialize, Clone)]
struct QuestionStats {
    #[serde(default)]
    correct_count: u32,
    #[serde(default)]
    incorrect_count: u32,
    #[serde(default)]
    last_answered: String,
    #[serde(default)]
    marked_for_reinforcement: bool,
}

impl Default for QuestionStats {
    fn default() -> Self {
        QuestionStats {
            correct_count: 0,
            incorrect_count: 0,
            last_answered: String::new(),
            marked_for_reinforcement: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct QuizData {
    categories: HashMap<String, Vec<(String, String)>>,
    #[serde(default)]
    question_stats: HashMap<String, QuestionStats>, // Maps "category:question" to stats
}

impl QuizData {
    fn new() -> Self {
        QuizData {
            categories: HashMap::new(),
            question_stats: HashMap::new(),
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

    fn get_question_key(category: &str, question: &str) -> String {
        format!("{}:{}", category, question)
    }

    fn mark_answer(&mut self, category: &str, question: &str, is_correct: bool) {
        let key = Self::get_question_key(category, question);
        let stats = self.question_stats.entry(key).or_insert_with(QuestionStats::default);
        
        if is_correct {
            stats.correct_count += 1;
            stats.marked_for_reinforcement = false; // Clear reinforcement flag on correct
        } else {
            stats.incorrect_count += 1;
            stats.marked_for_reinforcement = true; // Mark for reinforcement on wrong
        }
        
        stats.last_answered = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    }

    fn get_wrong_questions(&self, category: &str) -> Vec<(String, String)> {
        if let Some(questions) = self.categories.get(category) {
            questions
                .iter()
                .filter(|(q, _)| {
                    let key = Self::get_question_key(category, q);
                    if let Some(stats) = self.question_stats.get(&key) {
                        stats.marked_for_reinforcement && stats.incorrect_count > 0
                    } else {
                        false
                    }
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        }
    }

    fn check_if_learnt(&mut self, category: &str, question: &str) -> bool {
        let key = Self::get_question_key(category, question);
        if let Some(stats) = self.question_stats.get_mut(&key) {
            // If user has answered correctly at least 3 times in a row (or 2 correct after multiple wrongs)
            if stats.correct_count >= 2 && stats.incorrect_count > 0 {
                let ratio = stats.correct_count as f32 / (stats.correct_count + stats.incorrect_count) as f32;
                // Mark as learnt if >80% correct rate and has had wrong answers before
                if ratio > 0.8 {
                    stats.marked_for_reinforcement = false;
                    return true;
                }
            }
        }
        false
    }

    fn find_category_name(&self, input: &str) -> Option<String> {
        let input_lower = input.to_lowercase();
        self.categories.keys()
            .find(|key| key.to_lowercase() == input_lower)
            .map(|s| s.clone())
    }

    fn has_category(&self, input: &str) -> bool {
        self.find_category_name(input).is_some()
    }

    fn get_category(&self, input: &str) -> Option<&Vec<(String, String)>> {
        self.find_category_name(input)
            .and_then(|name| self.categories.get(&name))
    }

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
    // Empty answers are immediately wrong
    if user_answer.trim().is_empty() {
        return Ok(false);
    }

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

fn generate_follow_up_questions(
    client: &reqwest::blocking::Client,
    existing_questions: &[(String, String)],
    num_questions: usize,
    difficulty: &str,
    api_key: &str,
) -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
    let mut context = String::new();
    for (idx, (q, a)) in existing_questions.iter().enumerate() {
        context.push_str(&format!("Q{}: {}\nA{}: {}\n\n", idx + 1, q, idx + 1, a));
    }

    let difficulty_instruction = match difficulty {
        "easy" => "Generate EASY follow-up questions. These should test basic understanding and recall of the concepts.",
        "moderate" => "Generate MODERATE follow-up questions. These should test comprehension and simple application of concepts.",
        "difficult" => "Generate DIFFICULT follow-up questions. These should test deep understanding, synthesis, and critical thinking about the concepts.",
        _ => "Generate follow-up questions of mixed difficulty.",
    };

    let prompt = format!(
        "Based on these existing questions and answers about a specific topic:\n\n{}\n\n{}\n\nGenerate exactly {} new question and answer pairs on the SAME TOPIC.\n\nIMPORTANT RULES:\n- Every question MUST have a clear, definitive answer\n- Questions and answers must match and be related to each other\n- Do NOT generate questions without knowing the answer\n- Do NOT include unanswerable or ambiguous questions\n- Format EXACTLY as follows with no other text:\n\nQ1: [question]\nA1: [answer]\nQ2: [question]\nA2: [answer]\n\n(continue this pattern for all {} questions)\n\nNever deviate from this format.",
        context, difficulty_instruction, num_questions, num_questions
    );

    let request_body = GroqRequest {
        model: "llama-3.3-70b-versatile".to_string(),
        messages: vec![
            Message {
                role: "system".to_string(),
                content: "You are an expert educator generating high-quality follow-up questions. CRITICAL: You MUST generate questions with clear answers. Never generate unanswerable questions or hallucinate. Every question you generate must have a definitive correct answer that matches the context provided. Strictly follow the format requested.".to_string(),
            },
            Message {
                role: "user".to_string(),
                content: prompt,
            },
        ],
        temperature: 0.5,
    };

    let response = client
        .post("https://api.groq.com/openai/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", api_key))
        .header("Content-Type", "application/json")
        .json(&request_body)
        .send()?;

    let groq_response: GroqResponse = response.json()?;

    let content = groq_response
        .choices
        .first()
        .ok_or("No response from API")?
        .message
        .content
        .trim();

    let mut questions = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        
        if line.starts_with("Q") && line.contains(":") {
            if let Some(question_text) = line.split(':').nth(1) {
                let question = question_text.trim().to_string();
                
                if !question.is_empty() {
                    if i + 1 < lines.len() {
                        let answer_line = lines[i + 1].trim();
                        if answer_line.starts_with("A") && answer_line.contains(":") {
                            if let Some(answer_text) = answer_line.split(':').nth(1) {
                                let answer = answer_text.trim().to_string();
                                if !answer.is_empty() {
                                    questions.push((question, answer));
                                    i += 2;
                                    continue;
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }

    if questions.is_empty() {
        return Err("Failed to parse generated questions from API response".into());
    }

    Ok(questions)
}

fn generate_reinforcement_questions(
    client: &reqwest::blocking::Client,
    wrong_questions: &[(String, String)],
    api_key: &str,
) -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
    let mut context = String::new();
    context.push_str("The user has been getting these questions WRONG and needs to master them:\n\n");
    for (idx, (q, a)) in wrong_questions.iter().enumerate() {
        context.push_str(&format!("Q{}: {}\nA{}: {}\n\n", idx + 1, q, idx + 1, a));
    }

    let num_questions = wrong_questions.len().max(1).min(5);

    let prompt = format!(
        "{}\nBased on analyzing what the user is struggling with, generate {} targeted follow-up questions that will help them understand these concepts better. Focus on:\n1. Common misconceptions related to these topics\n2. Questions that test the same concepts from different angles\n3. Questions that build foundational understanding\n\nIMPORTANT:\n- Every question MUST have a clear answer\n- Questions should address the specific gaps shown in the wrong answers\n- Format EXACTLY as follows:\n\nQ1: [question]\nA1: [answer]\nQ2: [question]\nA2: [answer]\n\n(continue for {} questions)\n\nNever deviate from this format.",
        context, num_questions, num_questions
    );

    let request_body = GroqRequest {
        model: "llama-3.3-70b-versatile".to_string(),
        messages: vec![
            Message {
                role: "system".to_string(),
                content: "You are an expert educator analyzing student misconceptions. Generate targeted reinforcement questions that address specific learning gaps. Every question MUST have a definitive answer. Never hallucinate or generate unanswerable questions.".to_string(),
            },
            Message {
                role: "user".to_string(),
                content: prompt,
            },
        ],
        temperature: 0.6,
    };

    let response = client
        .post("https://api.groq.com/openai/v1/chat/completions")
        .header("Authorization", format!("Bearer {}", api_key))
        .header("Content-Type", "application/json")
        .json(&request_body)
        .send()?;

    let groq_response: GroqResponse = response.json()?;

    let content = groq_response
        .choices
        .first()
        .ok_or("No response from API")?
        .message
        .content
        .trim();

    let mut questions = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        
        if line.starts_with("Q") && line.contains(":") {
            if let Some(question_text) = line.split(':').nth(1) {
                let question = question_text.trim().to_string();
                
                if !question.is_empty() {
                    if i + 1 < lines.len() {
                        let answer_line = lines[i + 1].trim();
                        if answer_line.starts_with("A") && answer_line.contains(":") {
                            if let Some(answer_text) = answer_line.split(':').nth(1) {
                                let answer = answer_text.trim().to_string();
                                if !answer.is_empty() {
                                    questions.push((question, answer));
                                    i += 2;
                                    continue;
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }

    Ok(questions)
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

fn run_generated_quiz(
    generated_questions: Vec<(String, String)>,
    category_name: &str,
    data: &mut QuizData,
    api_key: &str,
) -> io::Result<(Vec<(String, String)>, Vec<(String, String)>)> {
    if generated_questions.is_empty() {
        println!("\nNo questions to quiz.");
        wait_for_enter_and_clear();
        return Ok((Vec::new(), Vec::new()));
    }

    println!("\nStarting generated quiz for: {}", category_name);
    println!("Total questions: {}\n", generated_questions.len());
    
    let client = reqwest::blocking::Client::new();

    let mut question_order: Vec<usize> = (0..generated_questions.len()).collect();
    question_order.shuffle(&mut rand::thread_rng());
    let mut current_position = 0;
    let mut correct = Vec::new();
    let mut incorrect = Vec::new();

    loop {
        if current_position >= question_order.len() {
            println!("\nAll questions completed!\n");
            break;
        }

        let index = question_order[current_position];
        current_position += 1;

        let (question, answer) = &generated_questions[index];

        println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("Question {}/{}", current_position, generated_questions.len());
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("{}", question);
        println!();

        let user_answer = read_input("Your answer (or type 'quit' to exit): ")?;

        if user_answer.trim() == "quit" {
            println!("\nQuiz ended early.");
            break;
        }

        println!("Checking...");
        match check_answer_with_groq(&client, question, answer, user_answer.trim(), api_key) {
            Ok(is_correct) => {
                if is_correct {
                    println!("✓ Correct! Your answer is semantically accurate.");
                    correct.push((question.clone(), answer.clone()));
                    data.mark_answer(category_name, question, true);
                } else {
                    println!("✗ Incorrect. Expected answer:\n{}", answer);
                    incorrect.push((question.clone(), answer.clone()));
                    data.mark_answer(category_name, question, false);
                }
            }
            Err(e) => {
                println!("Error checking answer: {}", e);
                println!("Falling back to exact match...");
                if user_answer.trim() == answer {
                    println!("✓ Correct!");
                    correct.push((question.clone(), answer.clone()));
                    data.mark_answer(category_name, question, true);
                } else {
                    println!("✗ Wrong! The answer was:\n{}", answer);
                    incorrect.push((question.clone(), answer.clone()));
                    data.mark_answer(category_name, question, false);
                }
            }
        }

        wait_for_enter_and_clear();
    }

    Ok((correct, incorrect))
}

fn run_reinforcement_mode(data: &mut QuizData, api_key: &str) -> io::Result<()> {
    display_categories(data);
    
    if data.categories.is_empty() {
        println!("\nNo categories available.");
        wait_for_enter_and_clear();
        return Ok(());
    }

    println!("\nEnter category name for reinforcement mode (or 'cancel' to go back):");
    let category_input = read_line("Category: ")?;
    
    if category_input == "cancel" {
        return Ok(());
    }

    if let Some(category_name) = data.find_category_name(&category_input) {
        let wrong_questions = data.get_wrong_questions(&category_name);

        if wrong_questions.is_empty() {
            println!("\n✓ Great! No questions marked for reinforcement in '{}'.", category_name);
            println!("You're doing well! Keep practicing to maintain your knowledge.");
            wait_for_enter_and_clear();
            return Ok(());
        }

        println!("\n Found {} questions you need to review.", wrong_questions.len());
        println!("Generating targeted reinforcement questions based on your mistakes...\n");

        let client = reqwest::blocking::Client::new();

        // Combine original wrong questions with generated reinforcement questions
        match generate_reinforcement_questions(&client, &wrong_questions, api_key) {
            Ok(generated_reinforcement) => {
                let mut combined_quiz = wrong_questions.clone();
                combined_quiz.extend(generated_reinforcement);
                
                println!("✓ Generated {} reinforcement questions\n", combined_quiz.len() - wrong_questions.len());
                println!("Starting reinforcement quiz...");
                println!("(Focus on understanding these concepts better)\n");

                let (correct, incorrect) = run_generated_quiz(
                    combined_quiz.clone(),
                    &category_name,
                    data,
                    api_key,
                )?;

                // Show reinforcement session summary
                let total = correct.len() + incorrect.len();
                let accuracy = if total > 0 {
                    (correct.len() as f32 / total as f32) * 100.0
                } else {
                    0.0
                };

                println!("\n╔════════════════════════════════════╗");
                println!("║   Reinforcement Session Summary    ║");
                println!("╚════════════════════════════════════╝");
                println!("\nCorrect: {}/{} ({:.1}%)", correct.len(), total, accuracy);
                println!("Incorrect: {}", incorrect.len());

                // Check which questions user has now learnt
                let mut learnt_questions = Vec::new();
                for (q, _) in &correct {
                    if data.check_if_learnt(&category_name, q) {
                        learnt_questions.push(q.clone());
                    }
                }

                if !learnt_questions.is_empty() {
                    println!("\n🎉 Great progress! You've mastered {} question(s):", learnt_questions.len());
                    for q in &learnt_questions {
                        println!("  ✓ {}", q);
                    }
                    data.save()?;
                } else if accuracy >= 80.0 {
                    println!("\n📈 Excellent! You're getting closer to mastering these topics!");
                    println!("Keep practicing reinforcement mode to solidify your understanding.");
                    data.save()?;
                } else {
                    println!("\n💡 Keep practicing! Reinforcement mode will help you improve.");
                    println!("Focus on understanding the concepts, not just memorizing answers.");
                    data.save()?;
                }
            }
            Err(e) => {
                println!("❌ Error generating reinforcement questions: {}", e);
            }
        }

        wait_for_enter_and_clear();
    } else {
        println!("Error: Category '{}' not found.", category_input);
        println!("Please enter an exact category name from the list above (case insensitive).");
        wait_for_enter_and_clear();
    }

    Ok(())
}

fn generate_questions_for_category(data: &mut QuizData, api_key: &str) -> io::Result<()> {
    display_categories(data);
    
    if data.categories.is_empty() {
        println!("\nNo categories available. Please add questions first.");
        wait_for_enter_and_clear();
        return Ok(());
    }

    println!("\nEnter category name to generate questions for (or 'cancel' to go back):");
    let category_input = read_line("Category: ")?;
    
    if category_input == "cancel" {
        return Ok(());
    }

    if let Some(category_name) = data.find_category_name(&category_input) {
        let existing_questions = data.get_category(&category_name).unwrap().clone();
        
        if existing_questions.is_empty() {
            println!("\nThis category has no questions yet. Add some questions first before generating follow-ups.");
            wait_for_enter_and_clear();
            return Ok(());
        }

        println!("\nHow many follow-up questions would you like to generate? (1-10)");
        let num_str = read_line("Number of questions: ")?;
        
        let num_questions: usize = match num_str.parse() {
            Ok(n) if n >= 1 && n <= 10 => n,
            _ => {
                println!("Invalid input. Please enter a number between 1 and 10.");
                wait_for_enter_and_clear();
                return Ok(());
            }
        };

        println!("\nWhat difficulty level would you like?");
        println!("1. Easy");
        println!("2. Moderate");
        println!("3. Difficult");
        let difficulty_choice = read_line("Choose (1-3): ")?;

        let difficulty = match difficulty_choice.as_str() {
            "1" => "easy",
            "2" => "moderate",
            "3" => "difficult",
            _ => {
                println!("Invalid choice. Defaulting to moderate.");
                "moderate"
            }
        };

        println!("\n⏳ Generating {} {} follow-up questions for '{}'...", num_questions, difficulty, category_name);
        println!("This may take a moment...\n");

        let client = reqwest::blocking::Client::new();
        
        match generate_follow_up_questions(&client, &existing_questions, num_questions, difficulty, api_key) {
            Ok(generated_questions) => {
                println!("✓ Successfully generated {} questions!\n", generated_questions.len());
                
                let (_, _) = run_generated_quiz(generated_questions.clone(), &category_name, data, api_key)?;

                println!("\nWould you like to add these {} generated questions to the '{}' category? (yes/no):", generated_questions.len(), category_name);
                let confirmation = read_line("Your choice: ")?;
                
                if confirmation.to_lowercase() == "yes" {
                    if let Some(cat_questions) = data.get_category_mut(&category_name) {
                        for (q, a) in generated_questions {
                            cat_questions.push((q, a));
                        }
                        println!("\n✓ Added all generated questions to '{}'!", category_name);
                        data.save()?;
                    }
                } else {
                    println!("\nGenerated questions discarded.");
                }
            }
            Err(e) => {
                println!("❌ Error generating questions: {}", e);
            }
        }

        wait_for_enter_and_clear();
    } else {
        println!("Error: Category '{}' not found.", category_input);
        println!("Please enter an exact category name from the list above (case insensitive).");
        wait_for_enter_and_clear();
    }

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
            edit_category_questions(data, &category)?;
            break;
        } else {
            println!("Error: Category '{}' not found.", category_input);
            println!("Please enter an exact category name from the list above (case insensitive).");
            wait_for_enter_and_clear();
            continue;
        }
    }

    Ok(())
}

fn edit_category_questions(data: &mut QuizData, category: &str) -> io::Result<()> {
    loop {
        print!("\x1B[2J\x1B[H");
        
        let questions = data.categories.get(category).unwrap();
        
        println!("\n╔════════════════════════════════════╗");
        println!("║  Category: {:<24}║", category);
        println!("╚════════════════════════════════════╝\n");

        if questions.is_empty() {
            println!("  (No questions in this category)");
        } else {
            for (idx, (q, a)) in questions.iter().enumerate() {
                let key = QuizData::get_question_key(category, q);
                let stats = data.question_stats.get(&key);
                
                let status = if let Some(s) = stats {
                    if s.marked_for_reinforcement {
                        "⚠️ NEEDS REVIEW"
                    } else if s.incorrect_count > 0 {
                        "📚 LEARNING"
                    } else if s.correct_count >= 2 {
                        "✓ MASTERED"
                    } else {
                        "🆕 NEW"
                    }
                } else {
                    "🆕 NEW"
                };

                println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
                println!("Question #{} [{}]", idx + 1, status);
                if let Some(s) = stats {
                    println!("  Correct: {} | Incorrect: {}", s.correct_count, s.incorrect_count);
                }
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

    if data.categories.len() == 1 {
        let (category_name, questions) = data.categories.iter().next().unwrap();
        println!("\nAuto-selecting only category: {}", category_name);
        return Some((category_name.clone(), questions.clone()));
    }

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
        }
    }
}

fn run_quiz(data: &mut QuizData, api_key: &str) -> io::Result<()> {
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
    let mut correct_count = 0;
    let mut incorrect_count = 0;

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
                    println!("✓ Correct! Your answer is semantically accurate.");
                    correct_count += 1;
                    data.mark_answer(&category_name, question, true);
                } else {
                    println!("✗ Incorrect. Expected answer:\n{}", answer);
                    incorrect_count += 1;
                    data.mark_answer(&category_name, question, false);
                }
            }
            Err(e) => {
                println!("Error checking answer: {}", e);
                println!("Falling back to exact match...");
                if user_answer.trim() == answer {
                    println!("✓ Correct!");
                    correct_count += 1;
                    data.mark_answer(&category_name, question, true);
                } else {
                    println!("✗ Wrong! The answer was:\n{}", answer);
                    incorrect_count += 1;
                    data.mark_answer(&category_name, question, false);
                }
            }
        }

        wait_for_enter_and_clear();
    }

    data.save()?;
    println!("\n╔════════════════════════════════════╗");
    println!("║       Session Summary              ║");
    println!("╚════════════════════════════════════╝");
    println!("Correct: {}", correct_count);
    println!("Incorrect: {}", incorrect_count);
    if correct_count + incorrect_count > 0 {
        let accuracy = (correct_count as f32 / (correct_count + incorrect_count) as f32) * 100.0;
        println!("Accuracy: {:.1}%", accuracy);
    }
    
    wait_for_enter_and_clear();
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
    println!("4. Generate Follow-up Questions");
    println!("5. Reinforcement Mode");
    println!("6. View Categories");
    println!("7. Exit");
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
            generate_questions_for_category(data, api_key)?;
        }
        "5" => {
            run_reinforcement_mode(data, api_key)?;
        }
        "6" => {
            display_categories(data);
            wait_for_enter_and_clear();
        }
        "7" => {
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
        match main_menu(&mut data, api_key.as_str()) {
            Ok(true) => continue,
            Ok(false) => break,
            Err(e) => {
                println!("Error: {}", e);
                break;
            }
        }
    }
}