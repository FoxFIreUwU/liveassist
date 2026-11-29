pub use stubmacros::command;
#[derive(Clone)] pub struct AppHandle;
// Как в настоящем tauri: `emit_all` доступен через `use tauri::Manager`. Здесь события никуда не уходят, их число запоминается.
pub static EMITTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
pub trait Manager {
    fn emit_all<S: Clone>(&self, event: &str, _payload: S) -> Result<(), String>;
}
impl Manager for AppHandle {
    fn emit_all<S: Clone>(&self, event: &str, _payload: S) -> Result<(), String> {
        EMITTED.lock().unwrap().push(event.to_string());
        Ok(())
    }
}
pub struct State<'a, T: Send + Sync + 'static>(pub &'a T);
impl<'a, T: Send + Sync + 'static> State<'a, T> { pub fn inner(&self) -> &'a T { self.0 } }
impl<'a, T: Send + Sync + 'static> std::ops::Deref for State<'a, T> { type Target = T; fn deref(&self) -> &T { self.0 } }
pub mod async_runtime {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Wake, Waker};
    use std::thread::{self, JoinHandle, Thread};
    struct W(Thread);
    impl Wake for W { fn wake(self: Arc<Self>) { self.0.unpark(); } }
    pub fn block_on<F: Future>(f: F) -> F::Output {
        let mut f = Box::pin(f);
        let waker = Waker::from(Arc::new(W(thread::current())));
        let mut cx = Context::from_waker(&waker);
        loop { match Pin::new(&mut f).poll(&mut cx) { Poll::Ready(v) => return v, Poll::Pending => thread::park() } }
    }
    static TASKS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());
    pub fn spawn<F>(f: F) where F: Future<Output = ()> + Send + 'static {
        let h = thread::spawn(move || block_on(f));
        TASKS.lock().unwrap().push(h);
    }
    pub fn join_all() {
        loop { let h = TASKS.lock().unwrap().pop(); match h { Some(h) => h.join().unwrap(), None => break } }
    }
}
