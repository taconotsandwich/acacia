use super::*;
use serde_json::json;
use std::{cell::Cell, rc::Rc};

struct OnDrop<F: FnOnce()>(Option<F>);
impl<F: FnOnce()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        self.0.take().unwrap()();
    }
}

fn call(invocations: &Invocations, operation: &str, id: &str) -> Value {
    invocations
        .call(&PluginScope::default(), operation, &json!({"id": id}))
        .unwrap()
}

#[test]
fn pending_futures_release_the_registry_during_poll_and_drop() {
    for cancel in [false, true] {
        let invocations = Rc::new(Invocations::default());
        let owner = Rc::downgrade(&invocations);
        let dropped = Rc::new(Cell::new(0));
        let count = dropped.clone();
        let guard = OnDrop(Some(move || {
            assert!(owner.upgrade().unwrap().0.try_borrow_mut().is_ok());
            count.set(count.get() + 1);
        }));
        let owner = Rc::downgrade(&invocations);
        let retained = Rc::new(RefCell::new(None::<Waker>));
        let saved = retained.clone();
        let mut polled = false;
        let future = std::future::poll_fn(move |cx| {
            let _keep_until_future_drops = &guard;
            assert!(owner.upgrade().unwrap().0.try_borrow_mut().is_ok());
            if std::mem::replace(&mut polled, true) {
                Poll::Ready(Ok(json!(42)))
            } else {
                *saved.borrow_mut() = Some(cx.waker().clone());
                Poll::Pending
            }
        });
        invocations
            .0
            .borrow_mut()
            .insert("job".into(), Box::pin(future));
        assert_eq!(
            call(&invocations, "agenticPoll", "job")["status"],
            "pending"
        );
        assert_eq!(dropped.get(), 0);
        let result = call(
            &invocations,
            if cancel {
                "agenticCancel"
            } else {
                "agenticPoll"
            },
            "job",
        );
        assert_eq!(result["status"], "complete");
        if cancel {
            assert_eq!(result["outcome"]["error"]["code"], "cancelled");
        } else {
            assert_eq!(result["outcome"]["value"], 42);
        }
        assert_eq!(dropped.get(), 1);
        assert!(invocations.0.borrow().is_empty());
        assert!(invocations.clear().is_empty());
        assert_eq!(dropped.get(), 1);
        drop(invocations);
        let waker = retained.borrow_mut().take().unwrap();
        let cloned = waker.clone();
        cloned.wake();
        waker.wake_by_ref();
    }
}

#[test]
fn a_panicking_poll_finishes_once_and_drops_its_future() {
    let invocations = Invocations::default();
    let dropped = Rc::new(Cell::new(false));
    let check = dropped.clone();
    let guard = OnDrop(Some(move || check.set(true)));
    let future = std::future::poll_fn(move |_| {
        let _keep_until_future_drops = &guard;
        panic!("poll failed");
    });
    invocations
        .0
        .borrow_mut()
        .insert("job".into(), Box::pin(future));
    let result = call(&invocations, "agenticPoll", "job");
    assert_eq!(result["status"], "complete");
    assert_eq!(result["outcome"]["error"]["code"], "tool_panicked");
    assert_eq!(result["outcome"]["error"]["message"], "poll failed");
    assert!(dropped.get());
    assert!(invocations.0.borrow().is_empty());
}

#[test]
fn retirement_drops_every_future_even_if_one_destructor_panics() {
    let invocations = Rc::new(Invocations::default());
    let dropped = Rc::new(Cell::new(0));
    for index in 0..3 {
        let owner = Rc::downgrade(&invocations);
        let count = dropped.clone();
        let guard = OnDrop(Some(move || {
            assert!(owner.upgrade().unwrap().0.try_borrow_mut().is_ok());
            count.set(count.get() + 1);
            if index == 0 {
                panic!("drop failed");
            }
        }));
        let future = std::future::poll_fn(move |_| {
            let _keep_until_future_drops = &guard;
            Poll::Pending
        });
        invocations
            .0
            .borrow_mut()
            .insert(index.to_string(), Box::pin(future));
    }
    assert_eq!(invocations.clear(), ["drop failed"]);
    assert_eq!(dropped.get(), 3);
    assert!(invocations.0.borrow().is_empty());
    assert!(invocations.clear().is_empty());
    assert_eq!(dropped.get(), 3);
}
