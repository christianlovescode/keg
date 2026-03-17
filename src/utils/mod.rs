use std::io::{self, Write};

pub fn print_logo() {
    // ANSI color codes for cyberpunk effect
    const CYAN: &str = "\x1b[96m";
    const MAGENTA: &str = "\x1b[95m";
    const YELLOW: &str = "\x1b[93m";
    const GREEN: &str = "\x1b[92m";
    const RESET: &str = "\x1b[0m";
    const BOLD: &str = "\x1b[1m";

    println!("\n{}{}", BOLD, CYAN);
    println!("╔═════════════════════════════════╗");
    println!("║                                 ║");
    println!("║  {}  ██╗░░██╗███████╗░██████╗  {}  ║", MAGENTA, CYAN);
    println!("║  {}  ██║░██╔╝██╔════╝██╔════╝  {}  ║", MAGENTA, CYAN);
    println!("║  {}  █████═╝░█████╗░░██║░░██╗  {}  ║", GREEN, CYAN);
    println!("║  {}  ██╔═██╗░██╔══╝░░██║░░╚██╗ {}  ║", GREEN, CYAN);
    println!("║  {}  ██║░╚██╗███████╗╚██████╔╝ {}  ║", YELLOW, CYAN);
    println!("║  {}  ╚═╝░░╚═╝╚══════╝░╚═════╝  {}  ║", YELLOW, CYAN);
    println!("║                                 ║");
    println!("║  {} C O N T E X T   O N   T A P {}  ║", MAGENTA, CYAN);
    println!("║                                 ║");
    println!("╚═════════════════════════════════╝{}\n", RESET);
}

pub fn show_progress_spinner(message: &str) {
    const SPINNER_CHARS: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    static mut SPINNER_INDEX: usize = 0;

    unsafe {
        print!("\r{} {} {}",
            SPINNER_CHARS[SPINNER_INDEX % SPINNER_CHARS.len()],
            message,
            " ".repeat(20)
        );
        SPINNER_INDEX += 1;
    }
    io::stdout().flush().ok();
}