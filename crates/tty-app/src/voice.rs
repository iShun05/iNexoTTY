//! Dictado por voz: el micrófono y el reconocimiento de Apple, sin salir del equipo.
//!
//! Se llama a `AVFoundation` y `Speech` directamente: sin servidores propios, sin claves y
//! sin guardar el audio. Los permisos se piden en orden (reconocimiento y micrófono) la
//! primera vez; sus textos de uso viven en `packaging/Info.plist` y el derecho de audio en
//! `packaging/inexotty.entitlements`.

use std::{
    ptr::NonNull,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use block2::RcBlock;
use objc2::{AnyThread, rc::Retained, runtime::Bool};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_avf_audio::{AVAudioEngine, AVAudioPCMBuffer, AVAudioTime};
use objc2_foundation::{NSError, NSLocale, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask, SFSpeechRecognizer,
    SFSpeechRecognizerAuthorizationStatus,
};

/// Dónde se avisa de lo que pasa. Se llama desde hilos del sistema.
pub type Notify = Arc<dyn Fn(Voice) + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub enum Voice {
    /// Los permisos están concedidos: se puede empezar a escuchar.
    Ready,
    /// Volumen de la voz, de 0 a 1.
    Level(f32),
    /// Lo entendido hasta ahora.
    Partial(String),
    /// Texto final; vacío si no se oyó nada.
    Done(String),
    Failed(Failure),
}

/// Un fallo explicado y, si lo arregla un ajuste del sistema, su dirección.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    pub settings: Option<&'static str>,
}

impl Failure {
    fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), settings: None }
    }

    fn settings(message: &str, url: &'static str) -> Self {
        Self { message: message.into(), settings: Some(url) }
    }
}

const SPEECH_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition";
const MIC_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
const DICTATION_SETTINGS: &str = "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";

/// Resultado de comprobar los permisos.
#[derive(Debug, PartialEq)]
pub enum Access {
    Granted,
    /// Se mostró el aviso del sistema; el resultado llega por `Notify`.
    Asking,
    Denied(Failure),
}

fn speech_status() -> SFSpeechRecognizerAuthorizationStatus {
    unsafe { SFSpeechRecognizer::authorizationStatus() }
}

fn mic_status() -> AVAuthorizationStatus {
    match unsafe { AVMediaTypeAudio } {
        Some(kind) => unsafe { AVCaptureDevice::authorizationStatusForMediaType(kind) },
        None => AVAuthorizationStatus::Denied,
    }
}

/// Comprueba los permisos y pide el que falte. Tras cada respuesta del usuario vuelve a
/// comprobar, así el segundo aviso (micrófono) sale solo y al final llega `Ready`.
pub fn access(notify: &Notify) -> Access {
    // Sin los textos de uso del paquete, macOS cierra la app al pedir el permiso.
    if !packaged() {
        return Access::Denied(Failure::new("El dictado solo funciona desde iNexoTTY.app (el binario suelto no tiene permisos)"));
    }
    let speech = speech_status();
    if speech == SFSpeechRecognizerAuthorizationStatus::Denied || speech == SFSpeechRecognizerAuthorizationStatus::Restricted {
        return Access::Denied(Failure::settings(
            "Activa el reconocimiento de voz de iNexoTTY en Ajustes del Sistema › Privacidad y seguridad",
            SPEECH_SETTINGS,
        ));
    }
    let mic = mic_status();
    if mic == AVAuthorizationStatus::Denied || mic == AVAuthorizationStatus::Restricted {
        return Access::Denied(Failure::settings(
            "Activa el micrófono de iNexoTTY en Ajustes del Sistema › Privacidad y seguridad",
            MIC_SETTINGS,
        ));
    }
    if speech == SFSpeechRecognizerAuthorizationStatus::NotDetermined {
        let notify = Arc::clone(notify);
        let handler = RcBlock::new(move |_: SFSpeechRecognizerAuthorizationStatus| proceed(&notify));
        unsafe { SFSpeechRecognizer::requestAuthorization(&handler) };
        return Access::Asking;
    }
    if mic == AVAuthorizationStatus::NotDetermined {
        let Some(kind) = (unsafe { AVMediaTypeAudio }) else {
            return Access::Denied(Failure::new("Este Mac no ofrece entrada de audio"));
        };
        let notify = Arc::clone(notify);
        let handler = RcBlock::new(move |_: Bool| proceed(&notify));
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(kind, &handler) };
        return Access::Asking;
    }
    Access::Granted
}

/// El ejecutable vive dentro de un `.app` con su `Info.plist`.
fn packaged() -> bool {
    std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
}

/// Continúa tras una respuesta del usuario a un aviso de permiso.
fn proceed(notify: &Notify) {
    match access(notify) {
        Access::Granted => notify(Voice::Ready),
        Access::Denied(failure) => notify(Voice::Failed(failure)),
        Access::Asking => {}
    }
}

/// Una escucha en marcha. Vive en el hilo principal: los objetos de Apple no se comparten.
pub struct Dictation {
    engine: Retained<AVAudioEngine>,
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    // El reconocedor debe seguir vivo mientras dure la tarea.
    _recognizer: Retained<SFSpeechRecognizer>,
    /// Tras cancelar ya no se avisa de nada.
    closed: Arc<AtomicBool>,
    stopped: bool,
    /// Se reconoce en el equipo; si no, lo hace Apple en sus servidores.
    pub local: bool,
}

/// Número de error de «no se oyó voz»: no es un fallo, solo no hay nada que escribir.
const NO_SPEECH: isize = 1110;
/// Números con los que Apple informa de una cancelación.
const CANCELLED: [isize; 3] = [216, 301, 203];
/// «Siri y el dictado están desactivados.»
const DICTATION_OFF: isize = 1101;

impl Dictation {
    /// Abre el micrófono y empieza a reconocer en el idioma indicado (por ejemplo `es-ES`).
    pub fn start(language: &str, notify: &Notify) -> Result<Self, Failure> {
        unsafe {
            let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str(language));
            let recognizer = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
                .ok_or_else(|| Failure::new(format!("El idioma «{language}» no se puede dictar en este Mac")))?;
            if !recognizer.isAvailable() {
                return Err(Failure::settings("El dictado no está disponible ahora mismo; actívalo en Ajustes del Sistema › Teclado", DICTATION_SETTINGS));
            }
            let request = SFSpeechAudioBufferRecognitionRequest::new();
            request.setShouldReportPartialResults(true);
            request.setAddsPunctuation(true);
            // En el equipo siempre que haya modelo del idioma; si no, lo avisa la app.
            let local = recognizer.supportsOnDeviceRecognition();
            request.setRequiresOnDeviceRecognition(local);

            let closed = Arc::new(AtomicBool::new(false));
            let last = Arc::new(Mutex::new(String::new()));
            let handler = {
                let (notify, closed, last) = (Arc::clone(notify), Arc::clone(&closed), Arc::clone(&last));
                RcBlock::new(move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
                    if closed.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Some(result) = result.as_ref() {
                        let text = result.bestTranscription().formattedString().to_string();
                        if let Ok(mut last) = last.lock() {
                            last.clone_from(&text);
                        }
                        notify(if result.isFinal() { Voice::Done(text) } else { Voice::Partial(text) });
                        return;
                    }
                    let Some(error) = error.as_ref() else { return };
                    let code = error.code();
                    let text = last.lock().map(|t| t.clone()).unwrap_or_default();
                    if !text.is_empty() || code == NO_SPEECH || CANCELLED.contains(&code) {
                        notify(Voice::Done(text));
                    } else if code == DICTATION_OFF {
                        notify(Voice::Failed(Failure::settings(
                            "El dictado está desactivado: actívalo en Ajustes del Sistema › Teclado › Dictado",
                            DICTATION_SETTINGS,
                        )));
                    } else {
                        notify(Voice::Failed(Failure::new(format!("No se pudo reconocer la voz: {}", error.localizedDescription()))));
                    }
                })
            };
            let task = recognizer.recognitionTaskWithRequest_resultHandler(&request, &handler);

            let engine = AVAudioEngine::new();
            let input = engine.inputNode();
            let format = input.outputFormatForBus(0);
            if format.sampleRate() <= 0.0 || format.channelCount() == 0 {
                task.cancel();
                return Err(Failure::new("No hay ningún micrófono disponible"));
            }
            let tap = {
                let (request, notify) = (request.clone(), Arc::clone(notify));
                RcBlock::new(move |buffer: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| {
                    let buffer = buffer.as_ref();
                    request.appendAudioPCMBuffer(buffer);
                    notify(Voice::Level(level(buffer)));
                })
            };
            // Los bloques se copian: pueden soltarse al volver.
            input.installTapOnBus_bufferSize_format_block(0, 4096, Some(&format), RcBlock::as_ptr(&tap));
            engine.prepare();
            if let Err(error) = engine.startAndReturnError() {
                input.removeTapOnBus(0);
                task.cancel();
                return Err(Failure::new(format!("No se pudo abrir el micrófono: {}", error.localizedDescription())));
            }
            Ok(Self { engine, request, task, _recognizer: recognizer, closed, stopped: false, local })
        }
    }

    fn stop_audio(&mut self) {
        if !self.stopped {
            self.stopped = true;
            unsafe {
                self.engine.inputNode().removeTapOnBus(0);
                self.engine.stop();
            }
        }
    }

    /// Cierra el micrófono; el texto final llega enseguida como `Done`.
    pub fn finish(&mut self) {
        self.stop_audio();
        unsafe { self.request.endAudio() };
    }

    /// Descarta lo dicho.
    pub fn cancel(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        self.stop_audio();
        unsafe { self.task.cancel() };
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        if !self.closed.load(Ordering::Relaxed) {
            self.cancel();
        }
    }
}

/// Volumen del bloque de audio entre 0 y 1; la raíz sube las voces bajas para que se vean.
fn level(buffer: &AVAudioPCMBuffer) -> f32 {
    unsafe {
        let frames = buffer.frameLength() as usize;
        let channels = buffer.floatChannelData();
        if frames == 0 || channels.is_null() {
            return 0.0;
        }
        let samples = std::slice::from_raw_parts((*channels).as_ptr(), frames);
        volume(samples)
    }
}

/// Valor eficaz de las muestras llevado a una escala visible.
fn volume(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    (mean.sqrt() * 9.0).sqrt().clamp(0.0, 1.0)
}

/// Abre el panel de Ajustes del Sistema indicado.
pub fn open_settings(url: &str) {
    let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_volumen_va_de_silencio_a_voz() {
        assert_eq!(volume(&[]), 0.0);
        assert_eq!(volume(&[0.0; 64]), 0.0);
        let speech = volume(&[0.05, -0.05, 0.05, -0.05]);
        assert!(speech > 0.4 && speech < 1.0, "{speech}");
        assert_eq!(volume(&[1.0, -1.0]), 1.0);
    }
}
