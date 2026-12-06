//! Dictado por voz: solo existe en macOS. En otros sistemas se avisa de que no está disponible
//! y el resto de la ventana no necesita saber la diferencia.

use std::sync::Arc;

pub type Notify = Arc<dyn Fn(Voice) + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub enum Voice {
    Ready,
    Level(f32),
    Partial(String),
    Done(String),
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    pub settings: Option<&'static str>,
}

#[derive(Debug, PartialEq)]
pub enum Access {
    Granted,
    Asking,
    Denied(Failure),
}

fn unavailable() -> Failure {
    Failure { message: "El dictado por voz solo está disponible en macOS".into(), settings: None }
}

pub fn access(_: &Notify) -> Access {
    Access::Denied(unavailable())
}

pub struct Dictation {
    pub local: bool,
}

impl Dictation {
    pub fn start(_: &str, _: &Notify) -> Result<Self, Failure> {
        Err(unavailable())
    }

    pub fn finish(&mut self) {}

    pub fn cancel(&mut self) {}
}

pub fn open_settings(_: &str) {}
