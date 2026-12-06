//! Servicio de Windows «MONQUIN web»: arranca solo con el PC, aunque nadie
//! abra MONQUIN. Instalarlo y quitarlo necesita permisos de administrador.

use std::ffi::OsString;
use std::sync::mpsc;
use std::time::Duration;

use windows_service::service::{
    ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode, ServiceInfo,
    ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};

use crate::servidor;

const NOMBRE: &str = "MonquinWeb";
const NOMBRE_VISIBLE: &str = "MONQUIN web (celulares)";
const DESCRIPCION: &str = "Atiende a los celulares de la tienda y a los administradores por Tailscale.";
const REGLA_TIENDA: &str = "MONQUIN web (red de la tienda)";
const REGLA_TAILSCALE: &str = "MONQUIN web (Tailscale)";

define_windows_service!(ffi_principal, principal);

/// Lo llama Windows al arrancar el servicio.
pub fn ejecutar() -> Result<(), String> {
    service_dispatcher::start(NOMBRE, ffi_principal).map_err(|e| format!("No se pudo arrancar el servicio: {e}"))
}

fn principal(_args: Vec<OsString>) {
    if let Err(e) = correr() {
        servidor::registrar(&format!("El servicio se ha detenido por un error: {e}"));
    }
}

fn correr() -> Result<(), String> {
    let (tx, rx) = mpsc::channel::<()>();
    let manejador = move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = tx.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let estado = service_control_handler::register(NOMBRE, manejador).map_err(|e| e.to_string())?;
    let poner = |s: ServiceState| {
        let _ = estado.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: s,
            controls_accepted: if s == ServiceState::Running {
                ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
            } else {
                ServiceControlAccept::empty()
            },
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::from_secs(10),
            process_id: None,
        });
    };
    poner(ServiceState::Running);

    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let resultado = rt.block_on(servidor::arrancar(async move {
        // Espera la orden de parar sin bloquear el servidor.
        let _ = tokio::task::spawn_blocking(move || rx.recv()).await;
    }));
    poner(ServiceState::Stopped);
    resultado
}

pub fn instalar() -> Result<(), String> {
    let gestor = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)
        .map_err(|e| format!("Hace falta ejecutarlo como administrador ({e})"))?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let info = ServiceInfo {
        name: NOMBRE.into(),
        display_name: NOMBRE_VISIBLE.into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe,
        launch_arguments: vec!["--servicio".into()],
        dependencies: vec![],
        account_name: None, // LocalSystem
        account_password: None,
    };
    let servicio = gestor
        .create_service(&info, ServiceAccess::CHANGE_CONFIG | ServiceAccess::START)
        .map_err(|e| format!("No se pudo crear el servicio (¿ya está instalado?): {e}"))?;
    let _ = servicio.set_description(DESCRIPCION);
    abrir_cortafuegos();
    servicio.start::<&str>(&[]).map_err(|e| format!("Servicio instalado, pero no arrancó: {e}"))?;
    println!("Servicio «{NOMBRE_VISIBLE}» instalado y en marcha (puerto {}).", servidor::puerto());
    Ok(())
}

pub fn desinstalar() -> Result<(), String> {
    let gestor = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| format!("Hace falta ejecutarlo como administrador ({e})"))?;
    let servicio = gestor
        .open_service(NOMBRE, ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE)
        .map_err(|e| format!("El servicio no está instalado: {e}"))?;
    if let Ok(s) = servicio.query_status() {
        if s.current_state != ServiceState::Stopped {
            let _ = servicio.stop();
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    servicio.delete().map_err(|e| e.to_string())?;
    for regla in [REGLA_TIENDA, REGLA_TAILSCALE] {
        let _ = netsh(&["advfirewall", "firewall", "delete", "rule", &format!("name={regla}")]);
    }
    println!("Servicio «{NOMBRE_VISIBLE}» quitado.");
    Ok(())
}

/// Deja entrar a los celulares: solo desde redes privadas (la de la tienda)
/// y desde las direcciones de Tailscale. Nunca desde internet.
fn abrir_cortafuegos() {
    let puerto = format!("localport={}", servidor::puerto());
    for regla in [REGLA_TIENDA, REGLA_TAILSCALE] {
        let _ = netsh(&["advfirewall", "firewall", "delete", "rule", &format!("name={regla}")]);
    }
    let _ = netsh(&[
        "advfirewall", "firewall", "add", "rule", &format!("name={REGLA_TIENDA}"), "dir=in", "action=allow",
        "protocol=TCP", &puerto, "profile=private,domain", "remoteip=localsubnet",
    ]);
    let _ = netsh(&[
        "advfirewall", "firewall", "add", "rule", &format!("name={REGLA_TAILSCALE}"), "dir=in", "action=allow",
        "protocol=TCP", &puerto, "profile=any", "remoteip=100.64.0.0/10",
    ]);
}

fn netsh(args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
    std::process::Command::new("netsh").args(args).status()
}
