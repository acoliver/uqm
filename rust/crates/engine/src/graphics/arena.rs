//! Session-local image names whose holders own the live mutable storage.
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::Rc;

struct Value<T> {
    key: u64,
    owner: Rc<Cell<usize>>,
    value: RefCell<T>,
}

impl<T> Drop for Value<T> {
    fn drop(&mut self) {
        self.owner.set(self.owner.get() - 1);
    }
}

/// An owned reference to a live value in one graphics session.
pub struct Handle<T>(Rc<Value<T>>);

impl<T> Handle<T> {
    #[cfg(test)]
    pub(crate) fn downgrade(&self) -> WeakHandle<T> {
        WeakHandle(Rc::downgrade(&self.0))
    }

    pub fn key(&self) -> u64 {
        self.0.key
    }
}

#[cfg(test)]
pub(crate) struct WeakHandle<T>(std::rc::Weak<Value<T>>);

#[cfg(test)]
impl<T> WeakHandle<T> {
    pub(crate) fn upgrade(&self) -> Option<Handle<T>> {
        self.0.upgrade().map(Handle)
    }
}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl<T> Eq for Handle<T> {}
impl<T> std::fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{}", self.key())
    }
}

/// Allocates names without owning the values. Frames, backing surfaces and
/// queued commands retain storage directly; their last drop frees it without
/// calling into renderer state.
pub struct Arena<T> {
    next: u64,
    live: Rc<Cell<usize>>,
    marker: std::marker::PhantomData<fn() -> T>,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Arena<T> {
    pub fn new() -> Self {
        Self {
            next: 0,
            live: Rc::new(Cell::new(0)),
            marker: std::marker::PhantomData,
        }
    }

    pub fn insert(&mut self, value: T) -> Handle<T> {
        let key = self.next;
        self.next = self
            .next
            .checked_add(1)
            .unwrap_or_else(|| panic!("image names exhausted"));
        self.live.set(self.live.get() + 1);
        Handle(Rc::new(Value {
            key,
            owner: self.live.clone(),
            value: RefCell::new(value),
        }))
    }

    fn check(&self, handle: &Handle<T>) {
        assert!(
            Rc::ptr_eq(&self.live, &handle.0.owner),
            "foreign graphics image {handle:?}"
        );
    }

    pub fn get<'a>(&self, handle: &'a Handle<T>) -> Ref<'a, T> {
        self.check(handle);
        handle.0.value.borrow()
    }

    pub fn get_mut<'a>(&self, handle: &'a Handle<T>) -> RefMut<'a, T> {
        self.check(handle);
        handle.0.value.borrow_mut()
    }

    pub fn pair_mut<'a>(
        &self,
        a: &'a Handle<T>,
        b: &'a Handle<T>,
    ) -> (RefMut<'a, T>, RefMut<'a, T>) {
        assert_ne!(a, b, "graphics image {a:?} borrowed twice");
        (self.get_mut(a), self.get_mut(b))
    }

    pub fn len(&self) -> usize {
        self.live.get()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_holder_releases_storage_without_the_allocator() {
        let mut arena = Arena::new();
        let first = arena.insert(1);
        let held = first.clone();
        let storage = Rc::downgrade(&first.0);
        drop(first);
        assert_eq!(arena.len(), 1);
        *arena.get_mut(&held) = 7;
        assert_eq!(*arena.get(&held), 7);
        drop(arena);
        assert!(storage.upgrade().is_some());
        drop(held);
        assert!(storage.upgrade().is_none());
    }

    #[test]
    fn pairs_borrow_two_values_in_argument_order() {
        let mut arena = Arena::new();
        let a = arena.insert(1);
        let b = arena.insert(2);
        let (mut y, mut x) = arena.pair_mut(&b, &a);
        *x += 10;
        *y += 20;
        drop((x, y));
        assert_eq!((*arena.get(&a), *arena.get(&b)), (11, 22));
        assert_eq!(arena.len(), 2);
        drop(a);
        drop(b);
        assert!(arena.is_empty());
    }

    #[test]
    fn independent_allocators_reject_foreign_images_even_with_the_same_key() {
        let mut first = Arena::new();
        let mut second = Arena::new();
        let a = first.insert(1);
        let b = second.insert(2);
        assert_eq!(a.key(), b.key());
        assert_ne!(a, b);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| first.get(&b)));
        assert!(result.is_err());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| second.get_mut(&a)));
        assert!(result.is_err());
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| first.pair_mut(&a, &a)));
        assert!(result.is_err());
    }
}
