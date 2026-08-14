use super::*;

// -------------------------------------------------------------------------------------------------
// Tests
// -------------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn raw_column_for<T: Send + Sync + 'static>() -> RawColumn {
        let drop_fn: Option<unsafe fn(*mut u8)> = if std::mem::needs_drop::<T>() {
            Some(|ptr: *mut u8| unsafe { ptr::drop_in_place(ptr as *mut T) })
        } else {
            None
        };
        RawColumn::new(
            ComponentTypeId::of::<T>(),
            Layout::new::<T>(),
            drop_fn,
            None,
        )
    }

    fn cloneable_raw_column_for<T: Clone + Send + Sync + 'static>() -> RawColumn {
        let drop_fn: Option<unsafe fn(*mut u8)> = if std::mem::needs_drop::<T>() {
            Some(|ptr: *mut u8| unsafe { ptr::drop_in_place(ptr as *mut T) })
        } else {
            None
        };
        let clone_fn: unsafe fn(*const u8, *mut u8) = |src, dst| unsafe {
            ptr::write(dst as *mut T, (*(src as *const T)).clone());
        };
        RawColumn::new(
            ComponentTypeId::of::<T>(),
            Layout::new::<T>(),
            drop_fn,
            Some(clone_fn),
        )
    }

    unsafe fn push_val<T: Send + Sync>(vec: &mut RawColumn, val: &T) {
        vec.push(val as *const T as *const u8);
    }

    unsafe fn get_val<T: Copy>(vec: &RawColumn, index: usize) -> T {
        let ptr = vec.get(index);
        ptr::read(ptr as *const T)
    }

    // --- push_and_get_roundtrip ---

    #[test]
    fn push_and_get_roundtrip() {
        let mut v = raw_column_for::<u32>();
        let values: [u32; 5] = [10, 20, 30, 40, 50];

        unsafe {
            for val in &values {
                push_val(&mut v, val);
            }
            for (i, expected) in values.iter().enumerate() {
                assert_eq!(get_val::<u32>(&v, i), *expected);
            }
        }
        assert_eq!(v.len(), 5);
    }

    // --- push_multiple_types ---

    #[test]
    fn push_multiple_types_f64() {
        let mut v = raw_column_for::<f64>();
        let values: [f64; 3] = [1.1, 2.2, 3.3];

        unsafe {
            for val in &values {
                push_val(&mut v, val);
            }
            for (i, expected) in values.iter().enumerate() {
                let got = get_val::<f64>(&v, i);
                assert!((got - expected).abs() < f64::EPSILON);
            }
        }
    }

    #[test]
    fn push_multiple_types_large_array() {
        let mut v = raw_column_for::<[u8; 64]>();
        let a: [u8; 64] = {
            let mut arr = [0u8; 64];
            for (i, b) in arr.iter_mut().enumerate() {
                *b = i as u8;
            }
            arr
        };
        let b: [u8; 64] = [0xAB; 64];

        unsafe {
            push_val(&mut v, &a);
            push_val(&mut v, &b);
            assert_eq!(get_val::<[u8; 64]>(&v, 0), a);
            assert_eq!(get_val::<[u8; 64]>(&v, 1), b);
        }
    }

    // --- swap_remove_middle ---

    #[test]
    fn swap_remove_middle() {
        let mut v = raw_column_for::<u32>();

        unsafe {
            push_val(&mut v, &1u32);
            push_val(&mut v, &2u32);
            push_val(&mut v, &3u32);
            // Remove index 1 (value 2); value 3 should move to index 1.
            v.swap_remove(1);
            assert_eq!(v.len(), 2);
            assert_eq!(get_val::<u32>(&v, 0), 1);
            assert_eq!(get_val::<u32>(&v, 1), 3);
        }
    }

    // --- swap_remove_last ---

    #[test]
    fn swap_remove_last() {
        let mut v = raw_column_for::<u32>();

        unsafe {
            push_val(&mut v, &10u32);
            push_val(&mut v, &20u32);
            push_val(&mut v, &30u32);
            v.swap_remove(2);
            assert_eq!(v.len(), 2);
            assert_eq!(get_val::<u32>(&v, 0), 10);
            assert_eq!(get_val::<u32>(&v, 1), 20);
        }
    }

    // --- swap_remove_single ---

    #[test]
    fn swap_remove_single() {
        let mut v = raw_column_for::<u32>();

        unsafe {
            push_val(&mut v, &42u32);
            v.swap_remove(0);
        }
        assert!(v.is_empty());
    }

    // --- drop_called ---

    struct DropCounter {
        counter: Arc<AtomicUsize>,
    }

    impl Drop for DropCounter {
        fn drop(&mut self) {
            self.counter.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn drop_called() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut v = raw_column_for::<DropCounter>();

        unsafe {
            for _ in 0..5 {
                let item = DropCounter {
                    counter: counter.clone(),
                };
                push_val(&mut v, &item);
                // Prevent item's own destructor from running; RawColumn now owns it.
                std::mem::forget(item);
            }
        }

        assert_eq!(counter.load(Ordering::SeqCst), 0);
        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 5);
    }

    // --- drop_on_swap_remove ---

    #[test]
    fn drop_on_swap_remove() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut v = raw_column_for::<DropCounter>();

        unsafe {
            for _ in 0..3 {
                let item = DropCounter {
                    counter: counter.clone(),
                };
                push_val(&mut v, &item);
                std::mem::forget(item);
            }

            // swap_remove index 0: drops element 0, moves element 2 to index 0.
            v.swap_remove(0);
        }

        // Exactly one drop should have fired (the removed element, not the moved one).
        assert_eq!(counter.load(Ordering::SeqCst), 1);

        // Dropping the RawColumn should drop the remaining two elements.
        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 3);
    }

    // --- alignment_respected ---

    #[repr(align(16))]
    #[derive(Clone, Copy, PartialEq, Debug)]
    struct Align16 {
        x: u64,
        y: u64,
    }

    #[test]
    fn alignment_respected() {
        let mut v = raw_column_for::<Align16>();

        let values = [
            Align16 { x: 1, y: 2 },
            Align16 { x: 3, y: 4 },
            Align16 { x: 5, y: 6 },
        ];

        unsafe {
            for val in &values {
                push_val(&mut v, val);
            }

            for (i, expected) in values.iter().enumerate() {
                let ptr = v.get(i);
                // Verify pointer alignment.
                assert_eq!(ptr as usize % 16, 0, "element {i} is not 16-byte aligned");
                assert_eq!(get_val::<Align16>(&v, i), *expected);
            }
        }
    }

    #[test]
    fn non_padded_layout_uses_aligned_stride() {
        let layout = Layout::from_size_align(97, 16).unwrap();
        let mut v = RawColumn::new(ComponentTypeId::of::<Align16>(), layout, None, None);

        let src_layout = Layout::from_size_align(97, 16).unwrap();
        let src = unsafe { alloc(src_layout) };
        assert!(!src.is_null());

        unsafe {
            for n in 0..6 {
                for i in 0..97 {
                    *src.add(i) = (n * 17 + i) as u8;
                }
                v.push(src);
            }
            dealloc(src, src_layout);

            assert_eq!(v.item_size(), 97);
            assert_eq!(v.item_stride(), 112);

            for index in 0..6 {
                let ptr = v.get(index);
                assert_eq!(
                    ptr as usize % 16,
                    0,
                    "element {index} is not 16-byte aligned"
                );
            }
            assert_eq!(*v.get(0), 0);
            assert_eq!(*v.get(0).add(96), 96);
            assert_eq!(*v.get(5), 85);
            assert_eq!(*v.get(5).add(96), 181);

            v.swap_remove(1);
            assert_eq!(v.len(), 5);
            assert_eq!(v.get(1) as usize % 16, 0);
            assert_eq!(*v.get(1), 85);
            assert_eq!(*v.get(1).add(96), 181);

            v.swap_remove_forget(0);
            assert_eq!(v.len(), 4);
            assert_eq!(v.get(0) as usize % 16, 0);
        }
    }

    // --- zst_support ---

    #[derive(Clone, Copy)]
    struct Zst;

    #[test]
    fn zst_support() {
        let mut v = raw_column_for::<Zst>();

        assert!(v.is_empty());

        unsafe {
            let zst = Zst;
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
        }
        assert_eq!(v.len(), 3);

        v.swap_remove(1);
        assert_eq!(v.len(), 2);

        v.swap_remove(0);
        v.swap_remove(0);
        assert!(v.is_empty());
    }

    struct DropZst;

    impl Drop for DropZst {
        fn drop(&mut self) {
            ZST_DROP_COUNT.fetch_add(1, Ordering::SeqCst);
        }
    }

    static ZST_DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn zst_drop_called_for_each_logical_element() {
        ZST_DROP_COUNT.store(0, Ordering::SeqCst);
        let mut v = raw_column_for::<DropZst>();

        unsafe {
            for _ in 0..3 {
                let zst = DropZst;
                push_val(&mut v, &zst);
                std::mem::forget(zst);
            }
        }

        v.swap_remove(1);
        assert_eq!(ZST_DROP_COUNT.load(Ordering::SeqCst), 1);

        drop(v);
        assert_eq!(ZST_DROP_COUNT.load(Ordering::SeqCst), 3);
    }

    #[derive(Default)]
    struct CloneZst;

    impl Clone for CloneZst {
        fn clone(&self) -> Self {
            ZST_CLONE_COUNT.fetch_add(1, Ordering::SeqCst);
            Self
        }
    }

    static ZST_CLONE_COUNT: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn zst_clone_invokes_clone_fn_per_element() {
        ZST_CLONE_COUNT.store(0, Ordering::SeqCst);
        let mut v = cloneable_raw_column_for::<CloneZst>();

        unsafe {
            for _ in 0..3 {
                let zst = CloneZst;
                push_val(&mut v, &zst);
            }
        }

        let cloned = v.clone_from();
        assert_eq!(cloned.len(), 3);
        assert_eq!(ZST_CLONE_COUNT.load(Ordering::SeqCst), 3);
    }

    // --- swap_remove_forget_moves_last ---

    #[test]
    fn swap_remove_forget_moves_last() {
        let mut v = raw_column_for::<u32>();

        unsafe {
            push_val(&mut v, &1u32);
            push_val(&mut v, &2u32);
            push_val(&mut v, &3u32);
        }

        // Forget index 1 (value 2); value 3 should move to index 1.
        v.swap_remove_forget(1);
        assert_eq!(v.len(), 2);
        unsafe {
            assert_eq!(get_val::<u32>(&v, 0), 1);
            assert_eq!(get_val::<u32>(&v, 1), 3);
        }
    }

    // --- swap_remove_forget_does_not_drop ---

    #[test]
    fn swap_remove_forget_does_not_drop() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut v = raw_column_for::<DropCounter>();

        unsafe {
            for _ in 0..3 {
                let item = DropCounter {
                    counter: counter.clone(),
                };
                push_val(&mut v, &item);
                std::mem::forget(item);
            }
        }

        // swap_remove_forget should NOT invoke drop_fn.
        v.swap_remove_forget(0);
        assert_eq!(counter.load(Ordering::SeqCst), 0);

        // Dropping the RawColumn should drop the remaining two elements.
        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 2);
    }

    // --- swap_remove_forget_last_element ---

    #[test]
    fn swap_remove_forget_last_element() {
        let mut v = raw_column_for::<u32>();

        unsafe {
            push_val(&mut v, &1u32);
            push_val(&mut v, &2u32);
            push_val(&mut v, &3u32);
        }

        // Forget the last element; no copy needed.
        v.swap_remove_forget(2);
        assert_eq!(v.len(), 2);
        unsafe {
            assert_eq!(get_val::<u32>(&v, 0), 1);
            assert_eq!(get_val::<u32>(&v, 1), 2);
        }
    }

    // --- swap_remove_forget_zst ---

    #[test]
    fn swap_remove_forget_zst() {
        let mut v = raw_column_for::<Zst>();

        unsafe {
            let zst = Zst;
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
        }
        assert_eq!(v.len(), 3);

        v.swap_remove_forget(1);
        assert_eq!(v.len(), 2);
    }

    // --- swap_remove_out_of_bounds (panic test) ---

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn swap_remove_out_of_bounds() {
        let mut v = raw_column_for::<u32>();
        unsafe {
            push_val(&mut v, &1u32);
            push_val(&mut v, &2u32);
        }
        v.swap_remove(2);
    }
}

// --- proptest_tests module ---

#[cfg(test)]
mod proptest_tests {
    use super::*;
    use proptest::prelude::*;

    fn raw_column_for_u32() -> RawColumn {
        RawColumn::new(
            ComponentTypeId::of::<u32>(),
            std::alloc::Layout::new::<u32>(),
            None,
            None,
        )
    }

    proptest! {
        #[test]
        fn push_swap_remove_len_lte_capacity(
            ops in proptest::collection::vec(0u8..2, 0..64usize),
        ) {
            let mut v = raw_column_for_u32();
            let mut logical_len: usize = 0;

            for op in ops {
                if op == 0 {
                    let val: u32 = 42;
                    unsafe { v.push(&val as *const u32 as *const u8) };
                    logical_len += 1;
                } else if logical_len > 0 {
                    v.swap_remove(0);
                    logical_len -= 1;
                }
                prop_assert!(v.len() <= v.capacity);
                prop_assert_eq!(v.len(), logical_len);
            }
        }
    }
}
