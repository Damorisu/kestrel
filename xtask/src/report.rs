use crate::out;

#[derive(Default)]
pub struct Outcome {
    pub checked: usize,
    pub violations: usize,
}

pub fn print(name: &str, result: Result<Outcome, String>) -> bool {
    match result {
        Ok(outcome) => {
            out::line(format_args!(
                "{name}: {} files, {} violations",
                outcome.checked, outcome.violations
            ));
            outcome.violations == 0
        }
        Err(message) => {
            out::error(format_args!("{name}: {message}"));
            false
        }
    }
}
