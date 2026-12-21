//! The REPL: type in Elysium, and it parses and checks it as you go.

use crate::error::Result;

/// Elysium REPL (Read-Eval-Print-Loop) for interactive exploration.
pub struct Repl;

impl Repl {
    pub fn new() -> Self {
        Repl
    }

    pub fn run(&mut self) -> Result<()> {
        println!("Elysium 2.0 REPL");
        println!("Type expressions or statements. Press Ctrl+C to exit.");
        println!("  :help     Show help");
        println!("  :exit     Exit the REPL");
        println!();

        let mut code_buffer = String::new();

        loop {
            let line = match read_line("elys> ") {
                Some(l) => l,
                None => break,
            };

            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if matches!(trimmed, "exit" | ":q" | ":quit") {
                break;
            }
            if matches!(trimmed, ":help" | ":h") {
                println!("Commands:");
                println!("  :help  :h     Show this help");
                println!("  :exit  :q     Exit the REPL");
                println!("  :reset        Clear the code buffer");
                continue;
            }
            if trimmed == ":reset" {
                code_buffer.clear();
                println!("Buffer cleared.");
                continue;
            }

            code_buffer.push_str(&line);
            code_buffer.push('\n');

            match eval_repl(&code_buffer) {
                Ok(output) => {
                    if !output.is_empty() {
                        println!("=> {}", output);
                    }
                }
                Err(e) => {
                    eprintln!("  {}", e.message);
                }
            }
        }

        println!("\nGoodbye!");
        Ok(())
    }
}

fn read_line(prompt: &str) -> Option<String> {
    use std::io::{self, Write};
    print!("{}", prompt);
    io::stdout().flush().ok()?;
    let mut line = String::new();
    match io::stdin().read_line(&mut line) {
        Ok(0) => None,
        Ok(_) => Some(line),
        Err(_) => None,
    }
}

fn eval_repl(code: &str) -> std::result::Result<String, crate::error::CompileError> {
    let mut parser = crate::parser::Parser::new(code);
    let program = parser.parse_program()?;
    let mut type_checker = crate::type_checker::TypeChecker::new();
    type_checker.check_program(&program)?;
    let mut ownership = crate::ownership::OwnershipChecker::new();
    ownership.check_program(&program)?;
    let item_count = program.items.len();
    Ok(format!(
        "OK ({} top-level item{})",
        item_count,
        if item_count == 1 { "" } else { "s" }
    ))
}
