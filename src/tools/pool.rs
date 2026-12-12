//! Bounded pool of reusable blocking CPU engines with cancellable permit acquisition.

use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, ensure};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

type LoadEngine<K, E> = dyn Fn(K) -> anyhow::Result<E> + Send + Sync;

pub(crate) struct EnginePool<K, E> {
    permits: Arc<Semaphore>,
    load: Box<LoadEngine<K, E>>,
    state: Mutex<State<K, E>>,
    limit: usize,
}

struct State<K, E> {
    idle: Vec<Entry<K, E>>,
    /// Includes engines currently borrowed or being loaded.
    count: usize,
}

impl<K, E> Default for State<K, E> {
    fn default() -> Self {
        Self {
            idle: Vec::new(),
            count: 0,
        }
    }
}

struct Entry<K, E> {
    key: K,
    engine: E,
}

impl<K, E> EnginePool<K, E>
where
    K: Eq + Clone,
{
    pub fn new(limit: usize, load: Box<LoadEngine<K, E>>) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(limit)),
            load,
            state: Mutex::default(),
            limit,
        }
    }

    /// Loads and probes one engine for `key` during startup, returning it to the idle pool.
    pub fn warm(&self, key: K) -> anyhow::Result<()> {
        drop(self.borrow(key)?);
        Ok(())
    }

    /// Waits cancellably for a pool permit, then runs `work` on a blocking thread with a
    /// reusable engine for `key`. Keeps awaiting the blocking task so the permit and engine
    /// stay held until native work finishes.
    pub async fn run_cancellable<T, F>(
        self: &Arc<Self>,
        key: K,
        cancellation: CancellationToken,
        cancelled: impl FnOnce() -> anyhow::Error + Send + 'static,
        work: F,
    ) -> anyhow::Result<T>
    where
        K: Send + Sync + 'static,
        E: Send + 'static,
        T: Send + 'static,
        F: FnOnce(&mut E) -> anyhow::Result<T> + Send + 'static,
    {
        let permit = tokio::select! {
            biased;
            () = cancellation.cancelled() => return Err(cancelled()),
            permit = self.permits.clone().acquire_owned() => permit?,
        };
        let pool = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            if cancellation.is_cancelled() {
                return Err(cancelled());
            }
            let mut lease = pool.borrow(key)?;
            if cancellation.is_cancelled() {
                return Err(cancelled());
            }
            work(lease.engine())
        })
        .await?
    }

    fn borrow(&self, key: K) -> anyhow::Result<Lease<'_, K, E>> {
        let replaced = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(index) = state.idle.iter().position(|entry| entry.key == key) {
                return Ok(Lease {
                    pool: self,
                    entry: Some(state.idle.swap_remove(index)),
                });
            }
            if state.count < self.limit {
                state.count += 1;
                None
            } else {
                ensure!(self.limit > 0, "engine pool limit must be positive");
                Some(
                    state
                        .idle
                        .pop()
                        .context("all engines in the pool are occupied")?,
                )
            }
        };
        let mut lease = Lease {
            pool: self,
            entry: None,
        };
        // Dispose of the evicted engine before allocating its replacement so peak memory stays
        // within `limit`.
        drop(replaced);
        let engine = (self.load)(key.clone())?;
        lease.entry = Some(Entry { key, engine });
        Ok(lease)
    }
}

struct Lease<'a, K: Eq + Clone, E> {
    pool: &'a EnginePool<K, E>,
    entry: Option<Entry<K, E>>,
}

impl<K: Eq + Clone, E> Lease<'_, K, E> {
    fn engine(&mut self) -> &mut E {
        &mut self.entry.as_mut().expect("loaded engine").engine
    }
}

impl<K: Eq + Clone, E> Drop for Lease<'_, K, E> {
    fn drop(&mut self) {
        let mut state = self
            .pool
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = self.entry.take() {
            state.idle.push(entry);
        } else {
            state.count -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use anyhow::anyhow;

    use super::*;

    struct CountedEngine {
        live: Arc<AtomicUsize>,
    }

    impl Drop for CountedEngine {
        fn drop(&mut self) {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn reuses_engines_and_respects_limit_across_keys() {
        let loaded = Arc::new(AtomicUsize::new(0));
        let live = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&loaded);
        let active = Arc::clone(&live);
        let pool = EnginePool::new(
            3,
            Box::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                assert!(active.fetch_add(1, Ordering::SeqCst) < 3);
                Ok(CountedEngine {
                    live: Arc::clone(&active),
                })
            }),
        );
        pool.warm("a").unwrap();
        pool.warm("b").unwrap();
        for _ in 0..5 {
            drop(pool.borrow("a").unwrap());
            drop(pool.borrow("b").unwrap());
        }
        assert_eq!(loaded.load(Ordering::SeqCst), 2);
        let first = pool.borrow("a").unwrap();
        let second = pool.borrow("a").unwrap();
        let third = pool.borrow("a").unwrap();
        assert_eq!(live.load(Ordering::SeqCst), 3);
        assert_eq!(loaded.load(Ordering::SeqCst), 4);
        assert!(pool.borrow("b").is_err());
        drop(first);
        let replacement = pool.borrow("b").unwrap();
        assert_eq!(live.load(Ordering::SeqCst), 3);
        drop((second, third, replacement));
        assert_eq!(live.load(Ordering::SeqCst), 3);
        drop(pool);
        assert_eq!(live.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn failed_lazy_load_rolls_back_capacity() {
        let fail = AtomicBool::new(true);
        let pool = EnginePool::new(
            1,
            Box::new(move |key: &str| {
                ensure!(!fail.swap(false, Ordering::SeqCst), "failed load");
                Ok(key.to_owned())
            }),
        );
        assert!(pool.borrow("a").is_err());
        assert_eq!(pool.borrow("a").unwrap().engine(), "a");
        assert_eq!(pool.borrow("b").unwrap().engine(), "b");
    }

    #[tokio::test]
    async fn run_cancellable_stops_waiting_when_permits_are_saturated() {
        let pool = Arc::new(EnginePool::new(1, Box::new(|()| Ok(()))));
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let holder = {
            let pool = Arc::clone(&pool);
            tokio::spawn(async move {
                pool.run_cancellable(
                    (),
                    CancellationToken::new(),
                    || anyhow!("cancelled"),
                    move |()| {
                        entered_tx.send(()).unwrap();
                        release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                        Ok(())
                    },
                )
                .await
            })
        };
        entered_rx.await.unwrap();

        let token = CancellationToken::new();
        let cancel_soon = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            cancel_soon.cancel();
        });
        let waiter = tokio::time::timeout(
            Duration::from_secs(2),
            pool.run_cancellable((), token, || anyhow!("OCR cancelled"), |()| Ok(())),
        )
        .await
        .expect("cancelled waiter must not block on saturated permit");
        assert_eq!(waiter.unwrap_err().to_string(), "OCR cancelled");

        release_tx.send(()).unwrap();
        holder.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn pre_cancelled_run_never_loads_an_engine() {
        let loads = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&loads);
        let pool = Arc::new(EnginePool::new(
            1,
            Box::new(move |()| {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
        ));
        let token = CancellationToken::new();
        token.cancel();
        let err = pool
            .run_cancellable((), token, || anyhow!("OCR cancelled"), |()| Ok(()))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "OCR cancelled");
        assert_eq!(loads.load(Ordering::SeqCst), 0);
    }
}
