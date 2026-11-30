//! Transiciones breves: un valor que va de un sitio a otro con salida suave.

use std::time::{Duration, Instant};

/// Valor animado. Fuera de una transición no pide fotogramas.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

/// Curva de salida cúbica: arranca rápido y frena al llegar.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl Tween {
    pub fn still(value: f32) -> Self {
        Self { from: value, to: value, start: Instant::now(), duration: Duration::ZERO }
    }

    /// Cambia el destino partiendo del valor actual, así puede interrumpirse sin saltos.
    pub fn go(&mut self, to: f32, duration: Duration, now: Instant) {
        if (self.to - to).abs() > f32::EPSILON {
            *self = Self { from: self.value(now), to, start: now, duration };
        }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    fn progress(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return 1.0;
        }
        now.saturating_duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32()
    }

    pub fn value(&self, now: Instant) -> f32 {
        self.from + (self.to - self.from) * ease_out(self.progress(now))
    }

    pub fn running(&self, now: Instant) -> bool {
        self.progress(now) < 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avanza_termina_y_se_interrumpe_sin_saltos() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut v = Tween::still(0.0);
        assert!(!v.running(t0));
        v.go(100.0, Duration::from_millis(200), t0);
        assert_eq!(v.value(t0), 0.0);
        let half = v.value(ms(100));
        assert!(half > 50.0 && half < 100.0, "{half}");
        assert!(v.running(ms(100)));
        // Invertir a medias parte de donde estaba.
        v.go(0.0, Duration::from_millis(200), ms(100));
        assert!((v.value(ms(100)) - half).abs() < 0.01);
        assert_eq!(v.value(ms(400)), 0.0);
        assert!(!v.running(ms(400)));
        // Pedir el mismo destino no reinicia.
        v.go(0.0, Duration::from_millis(200), ms(500));
        assert!(!v.running(ms(500)));
    }
}
