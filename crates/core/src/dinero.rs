//! Conversión entre céntimos (i64) y texto. Nunca usamos f64 para dinero.

/// 123456 -> "1.234,56"
pub fn formatear(centimos: i64) -> String {
    let signo = if centimos < 0 { "-" } else { "" };
    let abs = centimos.unsigned_abs();
    let enteros = (abs / 100).to_string();
    let decimales = abs % 100;

    let mut con_puntos = String::with_capacity(enteros.len() + enteros.len() / 3);
    for (i, c) in enteros.chars().enumerate() {
        if i > 0 && (enteros.len() - i) % 3 == 0 {
            con_puntos.push('.');
        }
        con_puntos.push(c);
    }
    format!("{signo}{con_puntos},{decimales:02}")
}

/// Acepta "12", "12,5", "12.50", "1.234,50" y devuelve céntimos.
pub fn parsear(texto: &str) -> Result<i64, String> {
    let t: String = texto.trim().chars().filter(|c| !c.is_whitespace()).collect();
    if t.is_empty() {
        return Err("Introduce un precio".into());
    }
    // Con coma, la coma es el decimal y los puntos son de miles.
    let normal = if t.contains(',') {
        t.replace('.', "").replace(',', ".")
    } else {
        t
    };
    let error = || format!("Precio no válido: \"{}\"", texto.trim());

    let (ent, dec) = match normal.split_once('.') {
        Some((e, d)) => (e, d),
        None => (normal.as_str(), ""),
    };
    let solo_digitos = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if (ent.is_empty() && dec.is_empty()) || !solo_digitos(ent) || !solo_digitos(dec) || dec.len() > 2 {
        return Err(error());
    }
    let e: i64 = if ent.is_empty() { 0 } else { ent.parse().map_err(|_| error())? };
    let d: i64 = match dec.len() {
        0 => 0,
        1 => dec.parse::<i64>().map_err(|_| error())? * 10,
        _ => dec.parse().map_err(|_| error())?,
    };
    e.checked_mul(100).and_then(|v| v.checked_add(d)).ok_or_else(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatea() {
        assert_eq!(formatear(0), "0,00");
        assert_eq!(formatear(5), "0,05");
        assert_eq!(formatear(150), "1,50");
        assert_eq!(formatear(123456), "1.234,56");
        assert_eq!(formatear(100000000), "1.000.000,00");
        assert_eq!(formatear(-250), "-2,50");
    }

    #[test]
    fn parsea() {
        assert_eq!(parsear("12"), Ok(1200));
        assert_eq!(parsear("12,5"), Ok(1250));
        assert_eq!(parsear("12.50"), Ok(1250));
        assert_eq!(parsear(" 1.234,56 "), Ok(123456));
        assert_eq!(parsear(",99"), Ok(99));
        assert!(parsear("").is_err());
        assert!(parsear("abc").is_err());
        assert!(parsear("1,234").is_err());
        assert!(parsear("1.2.3").is_err());
    }

    #[test]
    fn ida_y_vuelta() {
        for c in [0, 1, 99, 100, 123456, 987654321] {
            assert_eq!(parsear(&formatear(c)), Ok(c));
        }
    }
}
