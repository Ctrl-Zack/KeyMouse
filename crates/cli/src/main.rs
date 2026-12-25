use drivers::bk_mouse::{self as bk, Block, Dpi, Light, Mouse, Report};
use kmcore::{Error, Result, Transport};

const USAGE: &str = "\
km get                      show mouse settings
km backup                   print raw settings, one report per line
km restore <file>           write a backup made with `km backup`
km rate <125|250|500|1000>  set polling rate
km dpi <stage> <value>      change one DPI stage (from 1)";

const REPORTS: [Report; 4] = [bk::DPI, bk::LIGHT, bk::RATE, bk::BUTTONS];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Err(e) = run(&args) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(args: &[&str]) -> Result<()> {
    match args {
        ["get"] => {
            let (link, mut mouse) = bk::open_f5v2()?;
            println!("IGNIX F5V2 ({link:?})");
            show(&mut mouse)
        }
        ["backup"] => {
            let (_, mut mouse) = bk::open_f5v2()?;
            let profile = mouse.active_profile()?;
            for r in REPORTS {
                let block = mouse.read(r, profile)?;
                let hex: Vec<_> = block.bytes().iter().map(|b| format!("{b:02x}")).collect();
                println!("{}", hex.join(" "));
            }
            Ok(())
        }
        ["restore", file] => {
            let text = std::fs::read_to_string(file).map_err(|e| Error::Io(e.to_string()))?;
            let blocks = text.lines().map(parse_line).collect::<Result<Vec<_>>>()?;
            let (_, mut mouse) = bk::open_f5v2()?;
            for (r, profile, block) in blocks {
                mouse.write(r, profile, block)?;
                println!("restored report {:#04x}", r.id);
            }
            Ok(())
        }
        ["rate", hz] => {
            let hz = number(hz)?;
            let (_, mut mouse) = bk::open_f5v2()?;
            let profile = mouse.active_profile()?;
            let mut b = mouse.read(bk::RATE, profile)?;
            bk::encode_rate(hz, &mut b)?;
            let b = mouse.write(bk::RATE, profile, b)?;
            println!("polling rate: {} Hz", bk::decode_rate(&b)?);
            Ok(())
        }
        ["dpi", stage, value] => {
            let (stage, value) = (usize::from(number(stage)?), number(value)?);
            let (_, mut mouse) = bk::open_f5v2()?;
            let profile = mouse.active_profile()?;
            let mut b = mouse.read(bk::DPI, profile)?;
            let mut dpi = Dpi::decode(&b)?;
            *stage
                .checked_sub(1)
                .and_then(|i| dpi.stages.get_mut(i))
                .ok_or_else(|| Error::Invalid(format!("DPI stage {stage}")))? = value;
            dpi.encode(&mut b)?;
            let b = mouse.write(bk::DPI, profile, b)?;
            println!("DPI stages: {:?}", Dpi::decode(&b)?.stages);
            Ok(())
        }
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

fn number(s: &str) -> Result<u16> {
    s.parse().map_err(|_| Error::Invalid(format!("number {s:?}")))
}

fn parse_line(line: &str) -> Result<(Report, u8, Block)> {
    let bad = || Error::Invalid("not a backup file".into());
    let raw: Vec<u8> = line
        .split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).map_err(|_| bad()))
        .collect::<Result<_>>()?;
    let report = REPORTS.into_iter().find(|r| Some(&r.id) == raw.first()).ok_or_else(bad)?;
    let profile = *raw.get(2).filter(|p| (1..=5).contains(*p)).ok_or_else(bad)?;
    Ok((report, profile, Block::parse(report, profile, &raw)?))
}

fn show<T: Transport>(mouse: &mut Mouse<T>) -> Result<()> {
    let profile = mouse.active_profile()?;
    println!("profile:  {profile}");
    println!("rate:     {} Hz", bk::decode_rate(&mouse.read(bk::RATE, profile)?)?);
    println!("{:?}", Dpi::decode(&mouse.read(bk::DPI, profile)?)?);
    println!("{:?}", Light::decode(&mouse.read(bk::LIGHT, profile)?)?);
    let buttons = mouse.read(bk::BUTTONS, profile)?;
    for (name, slot) in bk::BUTTON_SLOTS {
        let a = bk::action(&buttons, slot);
        let label = bk::ACTIONS.iter().find(|&&(_, t)| t == a.0[0]).map_or("Key / other", |x| x.0);
        println!("{name:<8} {label} {:?}", a.0);
    }
    Ok(())
}
