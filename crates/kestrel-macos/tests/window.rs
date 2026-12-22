use kestrel_macos::{Client, Error as MacError, WindowOptions, run};
use kestrel_sys::Error as SysError;
use kestrel_ui::{DisplayList, Measure, Size as UiSize};
use std::{cell::Cell, rc::Rc, thread};
struct WorkerClient {
    drops: Rc<Cell<usize>>,
}

impl Client for WorkerClient {
    fn frame(
        &self,
        _size: UiSize,
        _dark: bool,
        _measure: &dyn Measure,
    ) -> Result<DisplayList, MacError> {
        Err(MacError::Invalid("unexpected frame"))
    }
}

impl Drop for WorkerClient {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn run_worker_rejects() -> Result<(), MacError> {
    let initial = UiSize::new(320.0, 240.0)?;
    let min = UiSize::new(200.0, 200.0)?;
    let handle = thread::spawn(move || {
        let drops = Rc::new(Cell::new(0));
        let result = run(
            WindowOptions {
                initial,
                min,
                dark: None,
            },
            Box::new(WorkerClient {
                drops: Rc::clone(&drops),
            }),
        );
        (result, drops.get())
    });
    let (result, drops) = handle
        .join()
        .map_err(|_| MacError::Invalid("worker join"))?;
    assert!(matches!(result, Err(MacError::Sys(SysError::Invalid(_)))));
    assert_eq!(drops, 1);
    Ok(())
}
