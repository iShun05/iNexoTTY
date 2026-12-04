//! Fragmentos de órdenes con variables (`$IP`, `$LHOST`, `$PUERTO`). Se escriben en el
//! panel sin pulsar Intro: el usuario los revisa antes de ejecutarlos.

use std::collections::BTreeMap;

/// Incluidos para laboratorios propios o autorizados. Se suman a los de la configuración.
pub const BUILTIN: [(&str, &str); 6] = [
    ("nmap: servicios y versiones de $IP", "nmap -sC -sV -oN nmap_$IP.txt $IP"),
    ("nmap: todos los puertos de $IP", "nmap -p- --min-rate 1000 -oN puertos_$IP.txt $IP"),
    ("Escuchar con nc en $PUERTO", "nc -lvnp $PUERTO"),
    ("Servir esta carpeta por HTTP en $PUERTO", "python3 -m http.server $PUERTO"),
    ("Cabeceras HTTP de $IP", "curl -sI http://$IP"),
    ("Ping a $IP", "ping -c 4 $IP"),
];

/// Variables con valor por defecto.
pub fn defaults() -> BTreeMap<String, String> {
    BTreeMap::from([("PUERTO".to_owned(), "4444".to_owned())])
}

/// Sustituye `$NOMBRE` y `${NOMBRE}`. Devuelve el texto y las variables que faltan.
pub fn expand(text: &str, vars: &BTreeMap<String, String>) -> (String, Vec<String>) {
    let (mut out, mut missing) = (String::new(), Vec::new());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        let braced = chars.peek() == Some(&'{');
        if braced {
            chars.next();
        }
        let mut name = String::new();
        while let Some(&n) = chars.peek() {
            if n.is_ascii_uppercase() || n.is_ascii_digit() || n == '_' {
                name.push(n);
                chars.next();
            } else {
                break;
            }
        }
        if braced && chars.peek() == Some(&'}') {
            chars.next();
        }
        match vars.get(&name).filter(|v| !v.is_empty()) {
            Some(value) => out.push_str(value),
            None if name.is_empty() => out.push('$'),
            None => {
                out.push('$');
                out.push_str(&name);
                if !missing.contains(&name) {
                    missing.push(name);
                }
            }
        }
    }
    (out, missing)
}

/// Un valor solo puede ser una palabra corta y sin caracteres de shell.
pub fn valid_value(value: &str) -> bool {
    !value.is_empty() && value.len() <= 255 && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '_' | '/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustituye_y_avisa_de_lo_que_falta() {
        let mut vars = defaults();
        vars.insert("IP".into(), "10.10.11.5".into());
        assert_eq!(expand("nmap -oN n_$IP.txt ${IP} -p $PUERTO", &vars), ("nmap -oN n_10.10.11.5.txt 10.10.11.5 -p 4444".into(), vec![]));
        assert_eq!(expand("nc $LHOST $PUERTO; echo $5 $", &vars), ("nc $LHOST 4444; echo $5 $".into(), vec!["LHOST".to_owned(), "5".to_owned()]));
        assert_eq!(expand("echo $HOME", &vars).1, vec!["HOME".to_owned()]);
    }

    #[test]
    fn solo_valores_seguros() {
        assert!(valid_value("10.10.14.2") && valid_value("dc01.lab.local") && valid_value("10.0.0.0/24"));
        assert!(!valid_value("1.2.3.4; rm") && !valid_value("$(id)") && !valid_value(""));
    }
}
