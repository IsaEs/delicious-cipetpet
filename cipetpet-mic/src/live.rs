use cipetpet_native::{Duyu, Mode, Result};
use std::sync::atomic::AtomicBool;

/// Restrict preview work to a rolling phrase. Freeze earlier words at a quiet cut.
/// The final pass always runs on the original audio, never on partial text.
#[derive(Default)]
pub struct Preview {
    session: u64,
    tail: Vec<f32>,
    prefix: String,
}
fn quiet_cut(x: &[f32], rate: usize) -> usize {
    let step = rate / 50;
    (6 * rate..9 * rate)
        .step_by(step)
        .min_by(|&a, &b| {
            let energy = |i: usize| x[i..i + step].iter().map(|v| v * v).sum::<f32>();
            energy(a).total_cmp(&energy(b))
        })
        .unwrap_or(8 * rate)
}
impl Preview {
    pub fn update(
        &mut self,
        model: &mut Duyu,
        id: u64,
        new: Vec<f32>,
        rate: u32,
    ) -> Result<String> {
        if self.session != id {
            *self = Self {
                session: id,
                ..Self::default()
            }
        }
        self.tail.extend(new);
        let r = rate as usize;
        let decode = |x: &[f32]| -> Result<String> {
            if !x.iter().any(|v| v.abs() > 0.001) {
                return Ok(String::new());
            }
            Ok(model
                .transcribe(x, rate, Mode::Ctc, &AtomicBool::new(false))?
                .text)
        };
        let mut decode = decode;
        while self.tail.len() >= 10 * r {
            let n = quiet_cut(&self.tail, r);
            let text = decode(&self.tail[..n])?;
            if !text.is_empty() {
                self.prefix.push_str(&text);
                self.prefix.push(' ');
            }
            self.tail.drain(..n);
        }
        Ok(format!("{}{}", self.prefix, decode(&self.tail)?)
            .trim()
            .to_owned())
    }
}
