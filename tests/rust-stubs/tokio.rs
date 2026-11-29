pub mod time {
    use std::time::Duration;
    pub async fn sleep(d: Duration) { std::thread::sleep(d / 20); }
}
pub mod sync {
    // Мини-версия tokio::sync::Mutex: `lock().await` ждёт, пока замок свободен; охранник можно держать через `.await` в `spawn`
    // (он `Send`: внутри только ссылка на флаг).
    pub struct Mutex<T> { busy: std::sync::atomic::AtomicBool, _t: std::marker::PhantomData<T> }
    pub struct MutexGuard<'a> { busy: &'a std::sync::atomic::AtomicBool }
    impl<T> Mutex<T> {
        pub fn new(_value: T) -> Mutex<T> { Mutex { busy: std::sync::atomic::AtomicBool::new(false), _t: std::marker::PhantomData } }
        pub async fn lock(&self) -> MutexGuard<'_> {
            use std::sync::atomic::Ordering;
            while self.busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            MutexGuard { busy: &self.busy }
        }
    }
    impl<'a> Drop for MutexGuard<'a> {
        fn drop(&mut self) { self.busy.store(false, std::sync::atomic::Ordering::SeqCst); }
    }
    pub mod oneshot {
        use std::future::Future;
        use std::pin::Pin;
        use std::sync::{Arc, Mutex};
        use std::task::{Context, Poll, Waker};
        struct Inner<T> { value: Option<T>, closed: bool, waker: Option<Waker> }
        pub struct Sender<T> { inner: Arc<Mutex<Inner<T>>> }
        pub struct Receiver<T> { inner: Arc<Mutex<Inner<T>>> }
        #[derive(Debug)] pub struct RecvError;
        pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
            let i = Arc::new(Mutex::new(Inner { value: None, closed: false, waker: None }));
            (Sender { inner: i.clone() }, Receiver { inner: i })
        }
        impl<T> Sender<T> {
            pub fn send(self, v: T) -> Result<(), T> {
                let mut g = self.inner.lock().unwrap();
                g.value = Some(v);
                if let Some(w) = g.waker.take() { w.wake(); }
                Ok(())
            }
        }
        impl<T> Drop for Sender<T> {
            fn drop(&mut self) {
                let mut g = self.inner.lock().unwrap();
                g.closed = true;
                if let Some(w) = g.waker.take() { w.wake(); }
            }
        }
        impl<T> Future for Receiver<T> {
            type Output = Result<T, RecvError>;
            fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
                let mut g = self.inner.lock().unwrap();
                if let Some(v) = g.value.take() { return Poll::Ready(Ok(v)); }
                if g.closed { return Poll::Ready(Err(RecvError)); }
                g.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}
