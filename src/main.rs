use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use chrono::Local;
use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyModifiers},
    execute,
    style::{Color, Print, ResetColor, SetForegroundColor},
    terminal::{disable_raw_mode, enable_raw_mode},
};
use serialport::SerialPort;

const DEFAULT_BAUD_RATE: u32 = 115200;
const READ_TIMEOUT_MS: u64 = 10;

fn print_colored(text: &str, color: Color) {
    execute!(
        io::stdout(),
        SetForegroundColor(color),
        Print(text),
        ResetColor
    )
    .ok();
}

fn list_ports() -> Result<Vec<serialport::SerialPortInfo>> {
    let ports = serialport::available_ports().context("Failed to enumerate serial ports")?;
    Ok(ports)
}

fn display_ports(ports: &[serialport::SerialPortInfo]) {
    println!();
    print_colored("Available serial ports:\n", Color::Cyan);
    for (i, port) in ports.iter().enumerate() {
        let desc = match &port.port_type {
            serialport::SerialPortType::UsbPort(info) => format!(
                " [USB] VID:{:04X} PID:{:04X}{}{}",
                info.vid,
                info.pid,
                info.manufacturer
                    .as_deref()
                    .map(|m| format!(" | {}", m))
                    .unwrap_or_default(),
                info.product
                    .as_deref()
                    .map(|p| format!(" - {}", p))
                    .unwrap_or_default(),
            ),
            serialport::SerialPortType::BluetoothPort => " [Bluetooth]".to_string(),
            serialport::SerialPortType::PciPort => " [PCI]".to_string(),
            serialport::SerialPortType::Unknown => String::new(),
        };
        print_colored(&format!("  [{}] ", i + 1), Color::Yellow);
        println!("{}{}", port.port_name, desc);
    }
    println!();
}

fn select_port(ports: &[serialport::SerialPortInfo]) -> Result<String> {
    if ports.is_empty() {
        return Err(anyhow!(
            "No serial ports found. Please connect a device and try again."
        ));
    }

    // Auto-select if only one port is available
    if ports.len() == 1 {
        let name = ports[0].port_name.clone();
        print_colored(
            &format!("Auto-selected the only available port: {}\n", name),
            Color::Green,
        );
        return Ok(name);
    }

    display_ports(ports);
    print_colored("Select port number (or press Enter for port 1): ", Color::Cyan);
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let input = input.trim();

    let index: usize = if input.is_empty() {
        1
    } else {
        input
            .parse::<usize>()
            .context("Please enter a valid number")?
    };

    if index == 0 || index > ports.len() {
        return Err(anyhow!(
            "Invalid selection: {}. Please choose between 1 and {}.",
            index,
            ports.len()
        ));
    }

    Ok(ports[index - 1].port_name.clone())
}

fn select_baud_rate() -> Result<u32> {
    let common_rates = [9600u32, 19200, 38400, 57600, 115200, 230400, 460800, 921600];

    print_colored("\nCommon baud rates:\n", Color::Cyan);
    for (i, rate) in common_rates.iter().enumerate() {
        let marker = if *rate == DEFAULT_BAUD_RATE { " (default)" } else { "" };
        print_colored(&format!("  [{}] ", i + 1), Color::Yellow);
        println!("{}{}", rate, marker);
    }
    println!();

    print_colored(
        &format!(
            "Enter baud rate (or press Enter for {}): ",
            DEFAULT_BAUD_RATE
        ),
        Color::Cyan,
    );
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let input = input.trim();

    if input.is_empty() {
        return Ok(DEFAULT_BAUD_RATE);
    }

    // Check if user selected a number from the list
    if let Ok(idx) = input.parse::<usize>() {
        if idx >= 1 && idx <= common_rates.len() {
            return Ok(common_rates[idx - 1]);
        }
    }

    // Try to parse as a direct baud rate value
    input
        .parse::<u32>()
        .context("Please enter a valid baud rate")
}

fn open_port(port_name: &str, baud_rate: u32) -> Result<Box<dyn SerialPort>> {
    serialport::new(port_name, baud_rate)
        .timeout(Duration::from_millis(READ_TIMEOUT_MS))
        .open()
        .with_context(|| format!("Failed to open port '{}' at {} baud", port_name, baud_rate))
}

fn run_terminal(
    port: Box<dyn SerialPort>,
    port_name: &str,
    baud_rate: u32,
    log_file: Option<Arc<Mutex<BufWriter<File>>>>,
) -> Result<()> {
    let port = Arc::new(Mutex::new(port));
    let port_reader = Arc::clone(&port);
    let log_writer = log_file.clone();

    print_colored(
        &format!(
            "\n--- Connected to {} at {} baud ---\n",
            port_name, baud_rate
        ),
        Color::Green,
    );
    if log_writer.is_some() {
        print_colored("Logging enabled\n", Color::Green);
    }
    print_colored("Press Ctrl+] or Ctrl+Q to exit\n\n", Color::DarkGrey);

    io::stdout().flush()?;

    // Spawn reader thread: reads from serial port and prints to stdout
    let reader_handle = thread::spawn(move || {
        let mut buf = [0u8; 1024];
        let mut line_buf = Vec::<u8>::new();
        let mut at_line_start = true;

        loop {
            let result = {
                let mut port = port_reader.lock().unwrap();
                port.read(&mut buf)
            };

            match result {
                Ok(0) => {}
                Ok(n) => {
                    let chunk = &buf[..n];
                    // Write raw bytes to stdout — handles both text and binary-ish output
                    io::stdout().write_all(chunk).ok();
                    io::stdout().flush().ok();

                    // Write to log file with local timestamps per line
                    if let Some(ref log) = log_writer {
                        for &byte in chunk {
                            if at_line_start {
                                let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
                                line_buf.extend_from_slice(
                                    format!("[{}] ", ts).as_bytes(),
                                );
                                at_line_start = false;
                            }
                            line_buf.push(byte);
                            if byte == b'\n' {
                                if let Ok(mut w) = log.lock() {
                                    w.write_all(&line_buf).ok();
                                    w.flush().ok();
                                }
                                line_buf.clear();
                                at_line_start = true;
                            }
                        }
                        // Flush partial line (no newline yet)
                        if !line_buf.is_empty() {
                            if let Ok(mut w) = log.lock() {
                                w.write_all(&line_buf).ok();
                                w.flush().ok();
                            }
                            line_buf.clear();
                            // Don't reset at_line_start — still mid-line
                        }
                    }
                }
                Err(ref e)
                    if e.kind() == io::ErrorKind::TimedOut
                        || e.kind() == io::ErrorKind::WouldBlock =>
                {
                    // Normal timeout, keep looping
                }
                Err(_) => {
                    // Port disconnected or error
                    break;
                }
            }
        }
    });

    // Main thread: read keyboard input and write to serial port
    enable_raw_mode()?;

    loop {
        if event::poll(Duration::from_millis(50))? {
            match event::read()? {
                Event::Key(KeyEvent {
                    code: KeyCode::Char(']'),
                    modifiers,
                    ..
                }) if modifiers.contains(KeyModifiers::CONTROL) => {
                    // Ctrl+] → exit
                    break;
                }
                Event::Key(KeyEvent {
                    code: KeyCode::Char('\x1d'),
                    ..
                }) => {
                    // Raw Ctrl+] (0x1D) fallback — some terminals send this
                    break;
                }
                Event::Key(KeyEvent {
                    code: KeyCode::Char('q'),
                    modifiers,
                    ..
                }) if modifiers.contains(KeyModifiers::CONTROL) => {
                    // Ctrl+Q → alternative exit
                    break;
                }
                Event::Key(KeyEvent {
                    code: KeyCode::Char('c'),
                    modifiers,
                    ..
                }) if modifiers.contains(KeyModifiers::CONTROL) => {
                    // Send Ctrl+C to the device
                    let mut port = port.lock().unwrap();
                    port.write_all(&[0x03])?;
                }
                Event::Key(KeyEvent {
                    code: KeyCode::Enter,
                    ..
                }) => {
                    let mut port = port.lock().unwrap();
                    port.write_all(b"\r\n")?;
                }
                Event::Key(KeyEvent {
                    code: KeyCode::Backspace,
                    ..
                }) => {
                    let mut port = port.lock().unwrap();
                    port.write_all(&[0x08])?; // BS
                }
                Event::Key(KeyEvent {
                    code: KeyCode::Char(c),
                    ..
                }) => {
                    let mut port = port.lock().unwrap();
                    let mut buf = [0u8; 4];
                    let s = c.encode_utf8(&mut buf);
                    port.write_all(s.as_bytes())?;
                }
                _ => {}
            }
        }
    }

    disable_raw_mode()?;

    println!();
    print_colored("\n--- Disconnected ---\n", Color::Yellow);

    drop(reader_handle); // reader will exit when port is dropped
    Ok(())
}

struct CliArgs {
    port: Option<String>,
    baud: Option<u32>,
    log: Option<String>,
}

fn print_usage() {
    println!("Usage: terminal-s [OPTIONS]");
    println!();
    println!("Options:");
    println!("  -p, --port <PORT>    Serial port (e.g. /dev/ttyUSB0)");
    println!("  -b, --baud <RATE>    Baud rate (default: {})", DEFAULT_BAUD_RATE);
    println!("  --log[=FILE]         Save log with timestamps (auto-named if no FILE)");
    println!("  -h, --help           Show this help");
}

fn parse_args() -> CliArgs {
    let args: Vec<String> = env::args().collect();
    let mut cli = CliArgs {
        port: None,
        baud: None,
        log: None,
    };

    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                std::process::exit(0);
            }
            "-p" | "--port" => {
                i += 1;
                if i < args.len() {
                    cli.port = Some(args[i].clone());
                } else {
                    eprintln!("Error: --port requires a value");
                    std::process::exit(1);
                }
            }
            "-b" | "--baud" => {
                i += 1;
                if i < args.len() {
                    match args[i].parse::<u32>() {
                        Ok(rate) => cli.baud = Some(rate),
                        Err(_) => {
                            eprintln!("Error: invalid baud rate '{}'", args[i]);
                            std::process::exit(1);
                        }
                    }
                } else {
                    eprintln!("Error: --baud requires a value");
                    std::process::exit(1);
                }
            }
            "--log" => {
                let ts = Local::now().format("%Y-%m-%d_%H-%M-%S");
                cli.log = Some(format!("term-rs_{}.log", ts));
            }
            _ if arg.starts_with("--port=") => {
                cli.port = Some(arg["--port=".len()..].to_string());
            }
            _ if arg.starts_with("--baud=") => {
                let val = &arg["--baud=".len()..];
                match val.parse::<u32>() {
                    Ok(rate) => cli.baud = Some(rate),
                    Err(_) => {
                        eprintln!("Error: invalid baud rate '{}'", val);
                        std::process::exit(1);
                    }
                }
            }
            _ if arg.starts_with("--log=") => {
                cli.log = Some(arg["--log=".len()..].to_string());
            }
            other => {
                eprintln!("Error: unknown argument '{}'", other);
                print_usage();
                std::process::exit(1);
            }
        }
        i += 1;
    }

    cli
}

fn main() {
    print_colored(
        r#"
  _____                   _____   _____ 
 |_   _|__ _ __ _ __ ___ |  __ \ / ____|
   | |/ _ \ '__| '_ ` _ \| |__) | (___  
   | |  __/ |  | | | | | |  _  / \___ \ 
   |_|\___|_|  |_| |_| |_|_| \_\_____/ 
"#,
        Color::Cyan,
    );
    print_colored("  A super simple serial terminal — written in Rust\n\n", Color::DarkGrey);

    let cli = parse_args();

    // Parse --log argument
    let log_file = match cli.log {
        Some(path) => {
            match OpenOptions::new().create(true).append(true).open(&path) {
                Ok(f) => {
                    print_colored(&format!("Log file: {}\n", path), Color::Green);
                    Some(Arc::new(Mutex::new(BufWriter::new(f))))
                }
                Err(e) => {
                    eprintln!("Warning: Could not open log file '{}': {}", path, e);
                    None
                }
            }
        }
        None => None,
    };

    // Port selection: use CLI arg or interactive
    let port_name = if let Some(name) = cli.port {
        print_colored(&format!("Port: {}\n", name), Color::Green);
        name
    } else {
        let ports = match list_ports() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("Error listing ports: {}", e);
                std::process::exit(1);
            }
        };
        match select_port(&ports) {
            Ok(name) => name,
            Err(e) => {
                eprintln!("Error selecting port: {}", e);
                std::process::exit(1);
            }
        }
    };

    // Baud rate selection: use CLI arg or interactive
    let baud_rate = if let Some(rate) = cli.baud {
        print_colored(&format!("Baud rate: {}\n", rate), Color::Green);
        rate
    } else {
        match select_baud_rate() {
            Ok(rate) => rate,
            Err(e) => {
                eprintln!("Error selecting baud rate: {}", e);
                std::process::exit(1);
            }
        }
    };

    // Open port
    let port = match open_port(&port_name, baud_rate) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Error opening port: {}", e);
            std::process::exit(1);
        }
    };

    // Run interactive terminal session
    if let Err(e) = run_terminal(port, &port_name, baud_rate, log_file) {
        disable_raw_mode().ok();
        eprintln!("Terminal error: {}", e);
        std::process::exit(1);
    }
}
