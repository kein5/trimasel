//! Headless TRIMASEL host: serves the local protocol without the VR overlay.
//!
//! Keys come from the console (one line at a time) or from `--type`, which
//! runs each time a keyboard session opens. See `--help`.

use std::io::BufRead;
use std::process::ExitCode;
use std::time::Instant;

use trimasel_conversion::{AsciiFallbackEngine, ConversionEngine, ResilientEngine, RestartPolicy};
use trimasel_platform::TransportError;
use trimasel_protocol::testing::EchoEngine;
use trimasel_protocol::{
    HostEvent, HostHandle, ProtocolServer, ServerConfig, ServerRuntime, local,
};
use trimasel_protocol_tools::{Args, Step, parse_script};

const HELP: &str = "\
trimasel-protocol-host: serve TRIMASEL's local protocol without the VR overlay

Usage: trimasel-protocol-host [options]

Options:
  --endpoint <name>   Endpoint to serve (default: your user's endpoint)
  --engine <name>     echo (default; test engine without conversion), ascii,
                      mozkey, or upstream (Mozc engines need Windows)
  --bundle <folder>   Conversion bundle folder for mozkey or upstream
  --profile <folder>  Mozc profile folder (default: TRIMASEL's profile)
  --zenz              Turn on Zenz context correction (mozkey)
  --type <keys>       Keys to type each time a keyboard session opens
  --once              Exit one second after the first keyboard session ends
  --help              Show this help

Keys (console lines and --type): characters are typed one by one.
  {space} {enter} {bs} {del} {esc} {tab} {left} {right} {up} {down}
  {home} {end}; actions {convert} {submit} {dismiss} {cancel} {clear}
  {resend}; {wait:MS} pauses; {{ and }} type braces.
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("trimasel-protocol-host: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args = Args::parse(std::env::args().skip(1), &["zenz", "once", "help"])?;
    if args.flag("help") {
        print!("{HELP}");
        return Ok(());
    }
    let known = [
        "endpoint", "engine", "bundle", "profile", "zenz", "type", "once", "help",
    ];
    if let Some(bad) = args.names().find(|n| !known.contains(n)) {
        return Err(format!("unknown option --{bad} (see --help)"));
    }
    if !args.positional.is_empty() {
        return Err(format!("unexpected argument {}", args.positional[0]));
    }
    let script = match args.value("type") {
        Some(s) => Some(parse_script(s)?),
        None => None,
    };
    let endpoint = match args.value("endpoint") {
        Some(e) => e.to_owned(),
        None => local::default_endpoint().map_err(|e| format!("no default endpoint: {e}"))?,
    };

    let _lock = instance_lock(&args)?;
    let mut engine = build_engine(&args)?;
    engine.start().map_err(|e| e.to_string())?;
    let server = ProtocolServer::new(engine, ServerConfig::default(), Instant::now());
    let listener = local::bind(&endpoint).map_err(|e| match e {
        TransportError::AddressInUse => {
            format!("{endpoint} is already served by another TRIMASEL or host")
        }
        other => format!("cannot listen on {endpoint}: {other}"),
    })?;
    let (runtime, events) = ServerRuntime::start(listener, server);
    println!("listening {endpoint}");

    let host = runtime.host();
    let console_host = host.clone();
    std::thread::spawn(move || console(console_host));

    for event in events {
        match &event {
            HostEvent::Opened(info) => {
                println!(
                    "opened session={} field={} client={} hint={:?} preceding={:?} undelivered={}",
                    info.session_id,
                    info.field_id,
                    info.client_name,
                    info.field_hint,
                    info.preceding_text,
                    info.undelivered.len()
                );
                if let Some(steps) = script.clone() {
                    let h = host.clone();
                    std::thread::spawn(move || run_steps(&h, &steps));
                }
            }
            HostEvent::State(state) => {
                let candidates = state
                    .candidates
                    .as_ref()
                    .map(|c| {
                        c.candidates
                            .iter()
                            .map(|c| c.text.as_str())
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .unwrap_or_default();
                println!(
                    "composition {:?} candidates [{candidates}] async_pending={} zenz_applied={}",
                    state.preedit.text(),
                    state.async_pending,
                    state.zenz_applied
                );
            }
            HostEvent::Committed {
                text, submit_field, ..
            } => {
                println!("commit {text:?} submit={submit_field}");
            }
            HostEvent::ContextUpdated { preceding_text } => {
                println!("context preceding={preceding_text:?}");
            }
            HostEvent::CommitRefused { text, .. } => println!("refused {text:?} (kept as draft)"),
            HostEvent::RestoredCommitAccepted { index, .. } => {
                println!("late acceptance removed retry at index {index}");
            }
            HostEvent::RetryListCleared => {}
            HostEvent::KeyUnhandled(k) => println!("unhandled key {:?}", k.key),
            HostEvent::Closed {
                session_id,
                reason,
                has_draft,
            } => {
                println!("closed session={session_id} reason={reason:?} has_draft={has_draft}");
                if args.flag("once") {
                    // Let the client send its last acknowledgements.
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    break;
                }
            }
        }
    }
    runtime.stop();
    Ok(())
}

fn run_steps(host: &HostHandle, steps: &[Step]) {
    for step in steps {
        match step {
            Step::Command(c) => {
                if !host.send(c.clone()) {
                    return;
                }
            }
            Step::Wait(d) => std::thread::sleep(*d),
        }
    }
}

fn console(host: HostHandle) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        match parse_script(&line) {
            Ok(steps) => run_steps(&host, &steps),
            Err(e) => eprintln!("{e}"),
        }
    }
}

fn build_engine(args: &Args) -> Result<ResilientEngine, String> {
    let primary: Box<dyn ConversionEngine> = match args.value("engine").unwrap_or("echo") {
        "echo" | "ascii" if args.flag("zenz") => {
            return Err("--zenz requires --engine mozkey".into());
        }
        "echo" => Box::new(EchoEngine::new()),
        "ascii" => Box::new(AsciiFallbackEngine::new()),
        name @ ("mozkey" | "upstream") => mozc_engine(name, args)?,
        other => return Err(format!("unknown engine {other} (see --help)")),
    };
    Ok(ResilientEngine::new(primary, RestartPolicy::default()))
}

#[cfg(windows)]
fn mozc_engine(name: &str, args: &Args) -> Result<Box<dyn ConversionEngine>, String> {
    use trimasel_conversion::{EngineFlavor, ZenzSettings};
    use trimasel_mozc::{MozcBackendConfig, WindowsMozcBackend};
    use trimasel_platform::StoragePaths;

    let bundle = args
        .value("bundle")
        .ok_or("--bundle <folder> is required for mozkey and upstream")?;
    let profile = match args.value("profile") {
        Some(p) => std::path::PathBuf::from(p),
        None => {
            StoragePaths::for_current_user()
                .map_err(|e| e.to_string())?
                .mozc_profile
        }
    };
    let flavor = if name == "mozkey" {
        EngineFlavor::Mozkey
    } else {
        EngineFlavor::UpstreamMozc
    };
    let mut config = MozcBackendConfig::new(flavor, bundle.into(), profile);
    if args.flag("zenz") {
        use trimasel_models::{ModelState, ModelStore, ZENZ_V3_2_SMALL};
        if flavor != EngineFlavor::Mozkey {
            return Err("--zenz requires --engine mozkey".into());
        }
        let test_models = config.server_dir.join("models");
        let folder = if test_models.is_dir() {
            test_models
        } else {
            StoragePaths::for_current_user()
                .map_err(|e| e.to_string())?
                .models
        };
        let ModelState::Ready(model) = ModelStore::new(folder)
            .check(&ZENZ_V3_2_SMALL)
            .map_err(|e| e.to_string())?
        else {
            return Err("--zenz requires a verified Zenz model".into());
        };
        config.zenz_model = Some(model.path().canonicalize().map_err(|e| e.to_string())?);
        config.zenz = ZenzSettings {
            enabled: true,
            ..ZenzSettings::default()
        };
        config.zenz.live_conversion = true;
    }
    Ok(Box::new(WindowsMozcBackend::windows(config)))
}

#[cfg(not(windows))]
fn mozc_engine(name: &str, _args: &Args) -> Result<Box<dyn ConversionEngine>, String> {
    Err(format!("the {name} engine needs Windows"))
}

/// Only one TRIMASEL conversion server per Windows user can run (M1, V3
/// decision 6), so a Mozc engine needs the per-user instance lock.
#[cfg(windows)]
fn instance_lock(
    args: &Args,
) -> Result<Option<trimasel_platform::windows::SingleInstanceLock>, String> {
    use trimasel_platform::windows::SingleInstanceLock;
    if !matches!(args.value("engine"), Some("mozkey" | "upstream")) {
        return Ok(None);
    }
    match SingleInstanceLock::acquire(SingleInstanceLock::DEFAULT_NAME) {
        Ok(Some(lock)) => Ok(Some(lock)),
        Ok(None) => Err("another TRIMASEL conversion server is running for your user".into()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(not(windows))]
fn instance_lock(_args: &Args) -> Result<Option<()>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zenz_requires_mozkey_even_with_the_default_engine() {
        for options in [
            &["--zenz"][..],
            &["--zenz", "--engine", "echo"],
            &["--zenz", "--engine", "ascii"],
        ] {
            let args = Args::parse(options.iter().map(|s| s.to_string()), &["zenz"]).unwrap();
            assert_eq!(
                build_engine(&args).err().as_deref(),
                Some("--zenz requires --engine mozkey")
            );
        }
    }
}
