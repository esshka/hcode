sym("SearchParams") | find("    /// Maximum output tokens") | before(r#"
    /// Maximum number of matching lines in the output (default: no limit)
    pub max: Option<usize>,"#)
sym("src/review.rs::search") | find("let found: Vec<usize>") | replace("let mut found: Vec<usize>")
sym("src/review.rs::search") | find("hits += found.len();") | line | before("        found.truncate(p.max.map_or(usize::MAX, |max| max - hits));\n        if found.is_empty() {\n            continue;\n        }")
file("src/main.rs") | span("short = 'C'", "context: usize") | after("        #[arg(long)]\n        max: Option<usize>,")
sym("src/main.rs::run") | span("Command::Search", "Command::Edit") | find("context,") | all | replace("context,\nmax,")
