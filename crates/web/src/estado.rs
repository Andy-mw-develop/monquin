//! Estado del servidor: base de datos, configuración y sesiones abiertas.
//!
//! Las sesiones viven en memoria: si se reinicia el servicio, hay que volver
//! a entrar con el PIN. Cada sesión guarda su propio ticket en curso.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use monquin_core::config::Config;
use monquin_core::modelos::{Producto, Usuario};
use monquin_core::PgPool;

/// Sin usar la sesión durante este tiempo, se cierra sola.
pub const INACTIVIDAD_TIENDA: Duration = Duration::from_secs(8 * 3600);
/// Desde fuera de la tienda (Tailscale) se cierra antes.
pub const INACTIVIDAD_REMOTA: Duration = Duration::from_secs(30 * 60);
const FALLOS_MAX: u32 = 5;
const ESPERA_FALLOS: Duration = Duration::from_secs(30);

pub const COOKIE: &str = "monquin";

/// De dónde llega cada petición.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origen {
    /// Red de la tienda (WiFi o cable) o el propio PC.
    Tienda,
    /// Túnel de Tailscale: solo administradores.
    Tailscale,
    /// Cualquier otra dirección (internet): se rechaza siempre.
    Prohibido,
}

impl Origen {
    pub fn de(ip: IpAddr) -> Origen {
        match ip {
            IpAddr::V4(v4) => {
                let o = v4.octets();
                // Tailscale usa 100.64.0.0/10.
                if o[0] == 100 && (64..=127).contains(&o[1]) {
                    Origen::Tailscale
                } else if v4.is_loopback() || v4.is_private() || v4.is_link_local() {
                    Origen::Tienda
                } else {
                    Origen::Prohibido
                }
            }
            IpAddr::V6(v6) => {
                if let Some(v4) = v6.to_ipv4_mapped() {
                    return Origen::de(IpAddr::V4(v4));
                }
                let s = v6.segments();
                // Tailscale usa fd7a:115c:a1e0::/48.
                if s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0 {
                    Origen::Tailscale
                } else if v6.is_loopback() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 {
                    Origen::Tienda
                } else {
                    Origen::Prohibido
                }
            }
        }
    }
}

pub struct Sesion {
    pub usuario: Usuario,
    pub carrito: Vec<(Producto, i32)>,
    pub aviso: Option<(String, bool)>,
    pub ultimo_uso: Instant,
    pub remota: bool,
}

#[derive(Default)]
struct Intentos {
    fallos: u32,
    bloqueado_hasta: Option<Instant>,
}

pub struct Estado {
    pub pool: PgPool,
    pub config: RwLock<Config>,
    sesiones: Mutex<HashMap<String, Sesion>>,
    intentos: Mutex<HashMap<IpAddr, Intentos>>,
}

impl Estado {
    pub fn new(pool: PgPool, config: Config) -> Self {
        Estado {
            pool,
            config: RwLock::new(config),
            sesiones: Mutex::new(HashMap::new()),
            intentos: Mutex::new(HashMap::new()),
        }
    }

    pub fn config(&self) -> Config {
        self.config.read().expect("config").clone()
    }

    // ------------------------------------------------------- Sesiones

    pub fn abrir_sesion(&self, usuario: Usuario, remota: bool) -> String {
        let token = token_aleatorio();
        let mut s = self.sesiones.lock().expect("sesiones");
        // Limpia sesiones caducadas de paso.
        s.retain(|_, v| !caducada(v));
        s.insert(
            token.clone(),
            Sesion { usuario, carrito: Vec::new(), aviso: None, ultimo_uso: Instant::now(), remota },
        );
        token
    }

    pub fn cerrar_sesion(&self, token: &str) {
        self.sesiones.lock().expect("sesiones").remove(token);
    }

    /// Cierra todas las sesiones de un usuario (p. ej. al darlo de baja).
    pub fn cerrar_sesiones_de(&self, usuario_id: i64) {
        self.sesiones.lock().expect("sesiones").retain(|_, v| v.usuario.id != usuario_id);
    }

    /// Usuario de la sesión, si sigue abierta. Renueva el tiempo de inactividad.
    pub fn usuario(&self, token: &str) -> Option<(Usuario, bool)> {
        let mut s = self.sesiones.lock().expect("sesiones");
        let sesion = s.get_mut(token)?;
        if caducada(sesion) {
            s.remove(token);
            return None;
        }
        sesion.ultimo_uso = Instant::now();
        Some((sesion.usuario.clone(), sesion.remota))
    }

    /// Acceso a la sesión para leer o cambiar su ticket en curso.
    pub fn con_sesion<R>(&self, token: &str, f: impl FnOnce(&mut Sesion) -> R) -> Option<R> {
        self.sesiones.lock().expect("sesiones").get_mut(token).map(f)
    }

    /// Actualiza el usuario guardado en sus sesiones (nombre o rol cambiados).
    pub fn actualizar_usuario(&self, u: &Usuario) {
        for s in self.sesiones.lock().expect("sesiones").values_mut() {
            if s.usuario.id == u.id {
                s.usuario = u.clone();
            }
        }
    }

    pub fn avisar(&self, token: &str, texto: impl Into<String>, error: bool) {
        let texto = texto.into();
        self.con_sesion(token, |s| s.aviso = Some((texto, error)));
    }

    pub fn tomar_aviso(&self, token: &str) -> Option<(String, bool)> {
        self.con_sesion(token, |s| s.aviso.take()).flatten()
    }

    // ------------------------------------------- Intentos fallidos (PIN)

    /// Segundos que quedan de espera para esta dirección, si está bloqueada.
    pub fn espera(&self, ip: IpAddr) -> Option<u64> {
        let mut m = self.intentos.lock().expect("intentos");
        let i = m.get_mut(&ip)?;
        match i.bloqueado_hasta {
            Some(hasta) if Instant::now() < hasta => Some((hasta - Instant::now()).as_secs() + 1),
            Some(_) => {
                i.bloqueado_hasta = None;
                None
            }
            None => None,
        }
    }

    /// Anota un fallo. Devuelve true si con este fallo queda bloqueada.
    pub fn fallo(&self, ip: IpAddr) -> bool {
        let mut m = self.intentos.lock().expect("intentos");
        let i = m.entry(ip).or_default();
        i.fallos += 1;
        if i.fallos >= FALLOS_MAX {
            i.fallos = 0;
            i.bloqueado_hasta = Some(Instant::now() + ESPERA_FALLOS);
            return true;
        }
        false
    }

    pub fn acierto(&self, ip: IpAddr) {
        self.intentos.lock().expect("intentos").remove(&ip);
    }
}

fn caducada(s: &Sesion) -> bool {
    let limite = if s.remota { INACTIVIDAD_REMOTA } else { INACTIVIDAD_TIENDA };
    s.ultimo_uso.elapsed() > limite
}

/// 32 bytes aleatorios en hexadecimal: imposible de adivinar.
fn token_aleatorio() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("generador aleatorio del sistema");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(ip: &str) -> Origen {
        Origen::de(ip.parse().unwrap())
    }

    #[test]
    fn origenes() {
        assert_eq!(o("192.168.1.20"), Origen::Tienda);
        assert_eq!(o("10.0.0.5"), Origen::Tienda);
        assert_eq!(o("172.20.1.1"), Origen::Tienda);
        assert_eq!(o("127.0.0.1"), Origen::Tienda);
        assert_eq!(o("::1"), Origen::Tienda);
        assert_eq!(o("100.101.102.103"), Origen::Tailscale);
        assert_eq!(o("fd7a:115c:a1e0::1"), Origen::Tailscale);
        assert_eq!(o("::ffff:100.64.0.1"), Origen::Tailscale);
        assert_eq!(o("8.8.8.8"), Origen::Prohibido);
        assert_eq!(o("100.128.0.1"), Origen::Prohibido);
        assert_eq!(o("2001:4860::8888"), Origen::Prohibido);
    }
}
