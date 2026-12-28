use std::path::PathBuf;
use std::sync::Arc;

use droidbridge::{Hub, host, rpc};

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => serve(&args[1..]),
        Some("--version" | "-V") => {
            println!("droidbridge {}", env!("CARGO_PKG_VERSION"));
        }
        Some("--uninstall") => {
            // DroidBridge stores preferences/rpc.json strictly inside its user data folder and
            // does not register launch agents or system drivers outside its directory.
            println!("uninstalled");
        }
        Some("--help" | "-h") => {
            println!(
                "droidbridge {}\n\nUSAGE:\n  droidbridge serve [--data <dir>] [--downloads <dir>]\n  droidbridge [--theme <theme>] [--lang <code>] [--settings] [--device <id>]\n  droidbridge --uninstall\n  droidbridge --version",
                env!("CARGO_PKG_VERSION")
            );
        }
        _ => launch_window(&args),
    }
}

fn launch_window(args: &[String]) {
    let Ok(exe) = std::env::current_exe() else {
        eprintln!("droidbridge: could not determine executable path");
        std::process::exit(1);
    };
    let window_exe = exe.with_file_name("droidbridge-window");
    if !window_exe.is_file() {
        eprintln!(
            "droidbridge-window not found next to {}. Run `droidbridge serve` for headless mode.",
            exe.display()
        );
        std::process::exit(1);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = std::process::Command::new(&window_exe).args(args).exec();
        eprintln!("failed to start {}: {err}", window_exe.display());
        std::process::exit(1);
    }
    #[cfg(not(unix))]
    {
        let status = std::process::Command::new(&window_exe).args(args).status();
        std::process::exit(status.map(|s| s.code().unwrap_or(1)).unwrap_or(1));
    }
}

fn serve(args: &[String]) {
    let places = host::places();
    let data_dir = arg_value(args, "--data")
        .map(PathBuf::from)
        .unwrap_or(places.data);
    let downloads_dir = arg_value(args, "--downloads")
        .map(PathBuf::from)
        .unwrap_or(places.downloads);

    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        eprintln!(
            "failed to create data directory {}: {e}",
            data_dir.display()
        );
        std::process::exit(1);
    }

    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    rt.block_on(async move {
        let token = host::generate_token();
        let hub = Arc::new(Hub::new(token.clone(), data_dir.clone(), downloads_dir));
        if let Err(e) = hub.manager.start_hotplug_watcher() {
            eprintln!("warning: USB hotplug watcher unavailable: {e}");
        }
        let _ = hub.manager.refresh_devices().await;

        let listener = match tokio::net::TcpListener::bind(("127.0.0.1", 0)).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("failed to bind loopback socket: {e}");
                std::process::exit(1);
            }
        };
        let port = listener.local_addr().expect("local addr").port();
        if let Err(e) = host::write_rpc_file(&data_dir, port, &token) {
            eprintln!("failed to write rpc.json: {e}");
            std::process::exit(1);
        }

        eprintln!(
            "droidbridge {} listening on 127.0.0.1:{port}",
            env!("CARGO_PKG_VERSION")
        );

        let pid = std::process::id();
        let shutdown_hub = Arc::clone(&hub);
        let shutdown_fut = async move {
            tokio::select! {
                _ = shutdown_hub.shutdown_notify.notified() => {},
                _ = wait_for_signal() => {},
            }
        };

        let app = rpc::router(Arc::clone(&hub), port);
        let server_res = axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_fut)
            .await;

        hub.manager.shutdown().await;
        host::remove_rpc_file_if_ours(&data_dir, pid);
        if let Err(e) = server_res {
            eprintln!("server stopped with error: {e}");
            std::process::exit(1);
        }
    });
}

async fn wait_for_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = async {
                if let Some(ref mut s) = sigterm {
                    let _ = s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {},
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
