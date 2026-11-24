use clap::Parser;
use foci_trace::args::{Cli, Command};

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::List(args) => foci_trace::record::run_list(args).map_err(|e| e.to_string()),
        Command::Record(args) => foci_trace::record::run_record(args).map_err(|e| e.to_string()),
        Command::Decode(args) => run_decode_cmd(args),
        Command::Analyze(args) => run_analyze_cmd(&args),
    };
    if let Err(err) = result {
        eprintln!("{err}");
        std::process::exit(1);
    }
}

fn run_decode_cmd(args: foci_trace::args::DecodeArgs) -> Result<(), String> {
    let input: Box<dyn std::io::Read> = if let Some(ref path) = args.input {
        if path.to_str() == Some("-") {
            Box::new(std::io::stdin())
        } else {
            Box::new(std::fs::File::open(path).map_err(|e| format!("open input: {e}"))?)
        }
    } else {
        Box::new(std::io::stdin())
    };
    let mut stdout = std::io::stdout();
    foci_trace::decode::run_decode(args, input, &mut stdout).map_err(|e| e.to_string())
}

fn run_analyze_cmd(args: &foci_trace::args::AnalyzeArgs) -> Result<(), String> {
    let mut stdout = std::io::stdout().lock();
    if let Err(error) = foci_trace::analyze::run_analyze(args, &mut stdout) {
        eprintln!("{error}");
        std::process::exit(error.exit_code());
    }
    Ok(())
}
