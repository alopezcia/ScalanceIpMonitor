use chrono::Local;
use rusqlite::{params, Connection, Result as SqlResult};
use serde::Deserialize;
use ssh2::Session;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
// Eliminado std::thread por redundancia
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};

#[derive(Deserialize, Clone)]
struct Config {
    scalance_host: String,
    username: String,
    password: String,
    interval_seconds: u64,
}

struct TargetDevice {
    id: i32,
    descripcion: String, // Ahora se usa en los logs de error
    ip_router: Option<String>,
    ip_tim: Option<String>,
    st_300: Option<String>,
    ip_publica: Option<String>,
}

define_windows_service!(ffi_service_main, monitor_service_main);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    service_dispatcher::start("ScalanceMonitor", ffi_service_main)?;
    Ok(())
}

fn monitor_service_main(_arguments: Vec<std::ffi::OsString>) {
    if let Err(e) = run_service() {
        log_to_file(&format!("Error fatal en el servicio: {}", e));
    }
}

fn run_service() -> Result<(), Box<dyn std::error::Error>> {
    let (shutdown_tx, shutdown_rx) = mpsc::channel();

    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Stop => {
                let _ = shutdown_tx.send(());
                ServiceControlHandlerResult::NoError
            }
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };

    let status_handle = service_control_handler::register("ScalanceMonitor", event_handler)?;

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    })?;

    let mut base_path = env::current_exe()?;
    base_path.pop();

    let config_path = base_path.join("config.json");
    let db_path = base_path.join("monitoreo.db");

    let config_data = fs::read_to_string(&config_path)?;
    let config: Config = serde_json::from_str(&config_data)?;

    setup_db(&db_path)?;

    loop {
        if let Ok(devices) = fetch_targets(&db_path) {
            let _ = run_cycle(&config, devices, &db_path);
        }

        // El timeout sustituye al thread::sleep y elimina el warning de thread
        if shutdown_rx.recv_timeout(Duration::from_secs(config.interval_seconds)).is_ok() {
            break;
        }
    }

    let _ = status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    });

    Ok(())
}

fn setup_db(path: &PathBuf) -> SqlResult<()> {
    let conn = Connection::open(path)?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            device_id INTEGER,
            tipo_ip TEXT,
            ip_address TEXT,
            status TEXT,
            timestamp DATETIME
        )",
        [],
    )?;
    Ok(())
}

fn fetch_targets(path: &PathBuf) -> SqlResult<Vec<TargetDevice>> {
    let conn = Connection::open(path)?;
    let mut stmt = conn.prepare("SELECT id, estacion, ip_router, ip_tim, st_300, ip_publica FROM stations")?;
    let rows = stmt.query_map([], |row| {
        Ok(TargetDevice {
            id: row.get(0)?,
            descripcion: row.get(1)?,
            ip_router: row.get(2)?,
            ip_tim: row.get(3)?,
            st_300: row.get(4)?,
            ip_publica: row.get(5)?,
        })
    })?;
    let mut devices = Vec::new();
    for r in rows { devices.push(r?); }
    Ok(devices)
}

fn run_cycle(config: &Config, devices: Vec<TargetDevice>, db_path: &PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let tcp = TcpStream::connect(&config.scalance_host)?;
    let mut sess = Session::new()?;
    sess.set_tcp_stream(tcp);
    sess.handshake()?;
    sess.userauth_password(&config.username, &config.password)?;

    let conn = Connection::open(db_path)?;

    for dev in devices {
        // Corrección de la lógica sim_viva (inicialización limpia)
        let sim_viva = if let Some(ref ip_sim) = dev.ip_publica {
            execute_and_log(&mut sess, &conn, dev.id, "SIM_Publica", ip_sim)?
        } else {
            true 
        };

        if sim_viva {
            if let Some(ref ip) = dev.ip_router { let _ = execute_and_log(&mut sess, &conn, dev.id, "Router", ip); }
            if let Some(ref ip) = dev.ip_tim { let _ = execute_and_log(&mut sess, &conn, dev.id, "TIM", ip); }
            if let Some(ref ip) = dev.st_300 { let _ = execute_and_log(&mut sess, &conn, dev.id, "PLC_ST300", ip); }
        } else {
            // Usamos la 'descripcion' para dejar constancia en el log de errores si falla la SIM
            log_to_file(&format!("Aviso: Estación '{}' incomunicada (SIM Offline)", dev.descripcion));
        }
    }
    Ok(())
}

fn execute_and_log(sess: &mut Session, conn: &Connection, dev_id: i32, tipo: &str, ip: &str) -> Result<bool, Box<dyn std::error::Error>> {
    let mut channel = sess.channel_session()?;
    channel.exec(&format!("ping {} count 2", ip))?;
    let mut output = String::new();
    channel.read_to_string(&mut output)?;
    let success = !output.contains("Received = 0") && !output.is_empty();
    
    conn.execute(
        "INSERT INTO logs (device_id, tipo_ip, ip_address, status, timestamp) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![dev_id, tipo, ip, if success { "ONLINE" } else { "OFFLINE" }, Local::now().to_string()],
    )?;
    Ok(success)
}

fn log_to_file(msg: &str) {
    if let Ok(mut path) = env::current_exe() {
        path.pop();
        path.push("service_events.log"); // Renombrado a events ya que ahora logueamos más cosas
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "[{}] {}", Local::now().format("%Y-%m-%d %H:%M:%S"), msg);
        }
    }
}