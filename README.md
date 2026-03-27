# StudyBuddy - Intelligent Quiz Application

An interactive, AI-powered quiz application built in Rust that generates, tracks, and adapts quiz questions using semantic AI evaluation and reinforcement learning principles.



## Overview

StudyBuddy is a terminal-based quiz platform that uses AI to help users memorize effectively. Unlike traditional quiz apps that only check for exact word-for-word answers, StudyBuddy uses semantic analysis (powered by Groq's LLaMA API) to evaluate whether user responses are conceptually correct, even if worded differently. The purpose of the program is to provide a digital method to carry out retrieval practice.

The application also tracks your progress across all questions and intelligently generates targeted reinforcement questions based on topics you struggle with, optimizing your studying.

## ✨ Features

### Core Features
- **AI-Powered Answer Evaluation**: Uses Groq API (LLaMA 3.3) with semantic matching to evaluate answers
- **Smart Question Tracking**: Maintains statistics on every question
- **Multi-Category Support**: Organizes questions into custom categories
- **Adaptive Difficulty**: Generate follow-up questions at easy, moderate, or difficult levels
- **Reinforcement Learning**: Automatically creates targeted questions for weak areas
- **Progress Monitoring**: View detailed statistics and mastery levels for all questions
- **Persistent Storage**: All data automatically saved to `quiz_data.json`

### User Experience Features
- **Multi-line Input**: Type questions and answers with line break support
- **Randomized Question Order**: Shuffle questions to test real understanding
- **Real-time Status Display**: See question mastery levels (NEW, LEARNING, MASTERED, NEEDS REVIEW)
- **Session Summaries**: Detailed accuracy and performance reports
- **Flexible Navigation**: Easy cancellation and menu navigation

### Question Management
- **Add Custom Questions**: Manually add Q&A pairs to any category
- **Generate Questions**: AI generates follow-up questions based on existing ones
- **Edit Questions**: Modify any question or answer in-place
- **Delete Questions**: Remove questions you no longer need
- **View All Questions**: Browse all questions by category with status indicators

## 📋 Prerequisites

- **Rust 1.70+** (install from [rustup.rs](https://rustup.rs/))
- **Groq API Key** (free tier available at [console.groq.com](https://console.groq.com))
- **Internet Connection** (for AI-powered features)

### System Requirements
- **OS**: Linux, macOS, Windows
- **RAM**: 256 MB minimum

## 🔧 Installation

### 1. Clone or Download the Project
```bash
git clone https://github.com/yigitcemakbas/Study-Buddy.git
cd Study-Buddy
```

### 2. Install Dependencies
Ensure Rust is installed, then build the project:
```bash
cargo build --release
```

### 3. Set Up Environment Variables
Create a `.env` file in the project root:
```bash
touch .env  # or create manually
```

Add your Groq API key:
```env
GROQ_API_KEY=your_api_key_here
```

### 4. Run the Application
```bash
cargo run --release
```

Or run the compiled binary directly:
```bash
./target/release/studytool
```

## ⚙️ Configuration

### Environment Variables
- **GROQ_API_KEY** (required): Your Groq API key for AI features

### Data Storage
- **quiz_data.json**: Automatically created in the same directory you run Study-Buddy in
  - Contains all categories, questions, answers, and statistics
  - Safe to copy or share with others

### Optional Configuration
You can modify these constants in `main.rs` if needed:
- `DATA_FILE`: Change the data storage filename
- API model: Currently uses `llama-3.3-70b-versatile`
- Temperature settings: Adjust AI creativity vs consistency

## 📖 Usage

### Main Menu

Upon launching, you'll see the main menu with these options:

```
1. Add Questions          - Manually input Q&A pairs
2. View/Edit Questions    - Browse, modify, or delete questions
3. Start Quiz             - Take a quiz in selected category
4. Generate Follow-up Q.  - AI-create questions based on existing ones
5. Reinforcement Mode     - Practice questions you got wrong
6. View Categories        - List all available categories
7. Exit                   - Quit the application
```

### Adding Questions

1. Select option **1** from the main menu
2. Enter a category name (new or existing)
3. Enter questions and answers
   - Type `newline` within answers for multi-line content
   - Type `done` when finished
4. Questions are automatically saved

**Example:**
```
Category: Biology
Q: What is photosynthesis?
A: The process by which plants convert light energy into chemical energy
Q: Name the three stages of photosynthesis
A: Light-dependent reactions, Calvin cycle, and photorespiration
Q: done
```

### Starting a Quiz

1. Select option **3** from the main menu
2. Choose a category or `all` for mixed questions
3. Answer each question as prompted
4. Type `quit` to end early

The app will:
- Randomize question order
- Use AI to evaluate your answer semantically
- Track correct/incorrect responses
- Show accuracy percentage at the end

### Generating Follow-up Questions

1. Select option **4** from the main menu
2. Choose a category with existing questions
3. Specify how many questions (1-10)
4. Select difficulty: Easy, Moderate, or Difficult
5. Review generated questions
6. Optionally add them to your category

**Difficulty Levels:**
- **Easy**: Tests basic recall and understanding
- **Moderate**: Tests comprehension and simple application
- **Difficult**: Tests synthesis, analysis, and critical thinking

### Reinforcement Mode

1. Select option **5** from the main menu
2. Choose a category
3. App identifies questions marked for reinforcement
4. AI generates targeted reinforcement questions
5. Take the combined quiz
6. Track progress on previously missed questions

**How It Works:**
- Questions marked "wrong" are flagged for reinforcement
- Once mastered, they're removed from reinforcement mode
- Each session generates new reinforcement questions based on your weak areas

### Viewing/Editing Questions

1. Select option **2** from the main menu
2. Choose a category
3. View all questions with status indicators:
   - **NEW**: Never answered
   - **LEARNING**: Some incorrect answers
   - **MASTERED**: ≥80% correct rate
   - **NEEDS REVIEW**: Recently answered incorrectly

**Edit Options:**
- Enter a question number to edit
- Type `delete <number>` to remove a question
- Type `back` to return to main menu

## 🏗️ Architecture

#### Key Functions

| Function | Purpose |
|----------|---------|
| `check_answer_with_groq()` | Semantically evaluates user answers via AI |
| `generate_follow_up_questions()` | Creates new questions based on existing content |
| `generate_reinforcement_questions()` | Generates targeted questions for weak areas |
| `run_quiz()` | Main quiz loop with random ordering |
| `run_reinforcement_mode()` | Reinforcement learning session |
| `read_input()` | Terminal input with multi-line support |

#### External Dependencies
- **crossterm**: Terminal manipulation (raw mode, cursor control)
- **reqwest**: HTTP client for Groq API
- **serde/serde_json**: Serialization for persistent storage
- **dotenv**: Environment variable loading
- **rand**: Question randomization
- **chrono**: Timestamp tracking

### Data Flow
```
User Input
    ↓
Question/Answer Validation
    ↓
Quiz Execution
    ↓
AI Semantic Evaluation (Groq API)
    ↓
Statistics Update
    ↓
Save to JSON
```

### Backup Strategy
- Data is saved after every operation
- JSON format allows easy manual editing
- File is human-readable for debugging
- Always backup `quiz_data.json` before major changes

## 🤖 API Integration

### Groq API Configuration

**Model Used:** `llama-3.3-70b-versatile`

**Answer Evaluation:**
- Prompt: Asks LLaMA if user's answer is semantically equivalent to correct answer
- Temperature: 0.1 (low for consistency)
- Response: Strict "YES" or "NO" only

**Question Generation:**
- Prompt: Provides existing Q&A context and difficulty level
- Temperature: 0.5-0.6 (moderate for creativity while maintaining quality)
- Format: Enforced Q&A pattern with validation

### Error Handling
- If API fails, falls back to exact string matching
- Network errors are caught and reported
- Invalid responses trigger graceful fallback


## 📌 Command Guide

### Main Menu Commands
```
1    → Add Questions
2    → View/Edit Questions
3    → Start Quiz
4    → Generate Questions
5    → Reinforcement Mode
6    → View Categories
7    → Exit
```

### During Question Input
```
newline  → Insert line break in answer
done     → Stop adding questions
cancel   → Return without saving
```

### During Quiz
```
quit     → End quiz session
[answer] → Submit your answer
```

### During Question Editing
```
<number>              → Edit question N
delete <number>       → Remove question N
back                  → Return to menu
newline               → Line break in edits
```

## ⌨️ Keyboard Shortcuts

| Key | Action |
|-----|--------|
| Enter | Submit answer/confirm |
| 'newline'| New line in multi-line input |
| Backspace | Delete character |
| Ctrl+C | Emergency exit |

## 📚 Examples

### Example 1: Creating a Physics Category

```
> Choose: 1 (Add Questions)
> Category: Physics
> Q: What is Newton's first law?
> A: An object at rest stays at rest unless acted upon by a force
> Q: What is acceleration?
> A: The rate of change of velocity
> Q: done
✓ Added 2 questions to Physics
```

### Example 2: Taking a Quiz

```
> Choose: 3 (Start Quiz)
> Select category: Physics

Question 1/2
━━━━━━━━━━━━━
What is Newton's first law?

> Your answer: objects don't move unless something makes them
Checking...
✓ Correct! Your answer is semantically accurate.

Question 2/2
━━━━━━━━━━━━━
What is acceleration?

> Your answer: how fast something speeds up
Checking...
✗ Incorrect. Expected answer:
The rate of change of velocity

Session Summary
━━━━━━━━━━━━━
Correct: 1
Incorrect: 1
Accuracy: 50.0%
```

### Example 3: Generating Follow-up Questions

```
> Choose: 4 (Generate Questions)
> Category: Physics
> Number of questions: 3
> Difficulty: 2 (Moderate)

Generating 3 moderate follow-up questions...
✓ Successfully generated 3 questions!

[Quiz of generated questions...]

> Add these to Physics? yes
✓ Added 3 questions to Physics!
```

### Example 4: Reinforcement Mode

```
> Choose: 5 (Reinforcement Mode)
> Category: Physics

Found 2 questions marked for reinforcement
Generating targeted reinforcement questions...

Starting reinforcement quiz...
[Quiz continues with original + generated questions]

Reinforcement Session Summary
━━━━━━━━━━━━━━━━━━━━━━━━━━
Correct: 2/3 (66.7%)
Incorrect: 1

Great progress! Keep practicing!
```

## 🔧 Troubleshooting

### Common Issues

**"GROQ_API_KEY must be set in .env file"**
- Solution: Create `.env` file with `GROQ_API_KEY=your_key`
- Verify file is in the same directory as the executable
- Check for typos in environment variable name

**API requests failing**
- Verify internet connection
- Check API key validity at console.groq.com
- Ensure rate limits not exceeded (wait a minute, try again)
- Fallback mechanism will use exact matching if API unavailable

**Multi-line input not working**
- Type `newline` literally in input field (not pressing Enter)

**Questions not saving**
- Verify write permissions in working directory
- Check disk space available
- `quiz_data.json` should be created automatically

**Terminal display corruption**
- Try clearing screen: `clear` (Linux/macOS) or `cls` (Windows)
- Restart the application
- Use a different terminal emulator

**Generated questions are low quality**
- Ensure existing questions are clear and well-formatted
- Provide at least 2-3 example questions per category
- Use higher difficulty levels for better specificity
- Try regenerating (API has some randomness)


## 🛠️ Development

### Building from Source

```bash
# Development build (faster compilation, slower execution)
cargo build

# Release build (optimized for performance)
cargo build --release

# Run tests (if added)
cargo test

# Format code
cargo fmt

# Lint code
cargo clippy
```

### Extending the Application

#### Adding a New Feature
1. Create a new function in `main.rs`
2. Call it from `main_menu()`
3. Update the menu display
4. Test with sample data

#### Customizing AI Behavior
Edit these constants:
```rust
// Answer checking strictness (lower = stricter)
temperature: 0.1,

// Question generation creativity (higher = more creative)
temperature: 0.5,

// System prompt (modify AI instructions)
role: "system".to_string(),
content: "You are an expert...".to_string(),
```

## 📄 License

MIT

## 🙏 Contributing

Contributions welcome! Please:
1. Test thoroughly before submitting
2. Document complex logic
3. Update this README if adding features


## 🎓 Learning Resources

- **Rust Book**: https://doc.rust-lang.org/book/
- **Groq API Docs**: https://docs.groq.com/
- **Terminal UI with Crossterm**: https://docs.rs/crossterm/
- **Quiz Pedagogy**: https://en.wikipedia.org/wiki/Retrieval_practice

---

**Last Updated:** 26-03-2026
