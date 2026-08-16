use super::*;

// -------------------------------------------------------------------------------------------------
// Tests
// -------------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn column_for(
        layout: Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
    ) -> ByteColumn {
        ByteColumn::new(ComponentTypeId::next_dynamic(), layout, drop_fn, clone_fn)
    }

    fn u32_column() -> ByteColumn {
        column_for(Layout::new::<u32>(), None, None)
    }

    fn read_u32(row: &[u8]) -> u32 {
        u32::from_ne_bytes(row.try_into().expect("u32 row has four bytes"))
    }

    fn counting_clone_fn(layout: Layout, counter: Arc<AtomicUsize>) -> CloneFn {
        // SAFETY: the glue copies every source byte into the destination and
        // reads no destination byte before writing it.
        unsafe {
            CloneFn::new(layout, move |source, destination| {
                for (slot, byte) in destination.iter_mut().zip(source) {
                    slot.write(*byte);
                }
                counter.fetch_add(1, Ordering::SeqCst);
            })
        }
    }

    // --- push_and_get_roundtrip ---

    #[test]
    fn push_and_get_roundtrip() {
        let mut v = u32_column();
        let values: [u32; 5] = [10, 20, 30, 40, 50];

        for value in values {
            v.push_bytes(&value.to_ne_bytes());
        }
        for (index, expected) in values.iter().enumerate() {
            assert_eq!(read_u32(v.row(index)), *expected);
        }
        assert_eq!(v.len(), 5);
    }

    // --- push_multiple_types ---

    #[test]
    fn push_multiple_types_f64() {
        let mut v = column_for(Layout::new::<f64>(), None, None);
        let values: [f64; 3] = [1.1, 2.2, 3.3];

        for value in values {
            v.push_bytes(&value.to_ne_bytes());
        }
        for (index, expected) in values.iter().enumerate() {
            let got = f64::from_ne_bytes(v.row(index).try_into().expect("f64 row has eight bytes"));
            assert!((got - expected).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn push_multiple_types_large_array() {
        let mut v = column_for(Layout::new::<[u8; 64]>(), None, None);
        let a: [u8; 64] = std::array::from_fn(|index| index as u8);
        let b = [0xAB; 64];

        v.push_bytes(&a);
        v.push_bytes(&b);
        assert_eq!(v.row(0), a);
        assert_eq!(v.row(1), b);
    }

    // --- swap_remove_middle ---

    #[test]
    fn swap_remove_middle() {
        let mut v = u32_column();
        for value in [1u32, 2, 3] {
            v.push_bytes(&value.to_ne_bytes());
        }

        v.swap_remove(1);
        assert_eq!(v.len(), 2);
        assert_eq!(read_u32(v.row(0)), 1);
        assert_eq!(read_u32(v.row(1)), 3);
    }

    // --- swap_remove_last ---

    #[test]
    fn swap_remove_last() {
        let mut v = u32_column();
        for value in [10u32, 20, 30] {
            v.push_bytes(&value.to_ne_bytes());
        }

        v.swap_remove(2);
        assert_eq!(v.len(), 2);
        assert_eq!(read_u32(v.row(0)), 10);
        assert_eq!(read_u32(v.row(1)), 20);
    }

    // --- swap_remove_single ---

    #[test]
    fn swap_remove_single() {
        let mut v = u32_column();
        v.push_bytes(&42u32.to_ne_bytes());
        v.swap_remove(0);
        assert!(v.is_empty());
    }

    // --- drop_called ---

    #[test]
    fn drop_called() {
        let counter = Arc::new(AtomicUsize::new(0));
        let drop_counter = Arc::clone(&counter);
        let layout = Layout::new::<u32>();
        let drop_fn = DropFn::new(layout, move |_| {
            drop_counter.fetch_add(1, Ordering::SeqCst);
        });
        let mut v = column_for(layout, Some(drop_fn), None);

        for value in 0..5u32 {
            v.push_bytes(&value.to_ne_bytes());
        }

        assert_eq!(counter.load(Ordering::SeqCst), 0);
        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 5);
    }

    // --- drop_on_swap_remove ---

    #[test]
    fn drop_on_swap_remove() {
        let counter = Arc::new(AtomicUsize::new(0));
        let drop_counter = Arc::clone(&counter);
        let layout = Layout::new::<u32>();
        let drop_fn = DropFn::new(layout, move |_| {
            drop_counter.fetch_add(1, Ordering::SeqCst);
        });
        let mut v = column_for(layout, Some(drop_fn), None);

        for value in 0..3u32 {
            v.push_bytes(&value.to_ne_bytes());
        }
        v.swap_remove(0);

        assert_eq!(counter.load(Ordering::SeqCst), 1);
        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 3);
    }

    // --- alignment_respected ---

    #[test]
    fn alignment_respected() {
        let layout = Layout::from_size_align(16, 16).expect("valid aligned row layout");
        let mut v = column_for(layout, None, None);

        for value in 0..100u8 {
            v.push_bytes(&[value; 16]);
        }

        for value in 0..100u8 {
            let row = v.row(usize::from(value));
            assert_eq!(row.as_ptr().addr() % 16, 0);
            assert_eq!(row, [value; 16]);
        }
    }

    #[test]
    fn non_padded_layout_uses_aligned_stride() {
        let layout = Layout::from_size_align(97, 16).expect("valid non-padded layout");
        let mut v = column_for(layout, None, None);

        for row_index in 0..6 {
            let row: [u8; 97] =
                std::array::from_fn(|byte_index| (row_index * 17 + byte_index) as u8);
            v.push_bytes(&row);
        }

        assert_eq!(v.item_size(), 97);
        assert_eq!(v.item_stride(), 112);
        for index in 0..6 {
            assert_eq!(v.row(index).as_ptr().addr() % 16, 0);
        }
        assert_eq!(v.row(0)[0], 0);
        assert_eq!(v.row(0)[96], 96);
        assert_eq!(v.row(5)[0], 85);
        assert_eq!(v.row(5)[96], 181);

        v.swap_remove(1);
        assert_eq!(v.len(), 5);
        assert_eq!(v.row(1).as_ptr().addr() % 16, 0);
        assert_eq!(v.row(1)[0], 85);
        assert_eq!(v.row(1)[96], 181);

        v.swap_remove_forget(0);
        assert_eq!(v.len(), 4);
        assert_eq!(v.row(0).as_ptr().addr() % 16, 0);
    }

    // --- zst_support ---

    #[test]
    fn zst_support() {
        let layout = Layout::from_size_align(0, 1).expect("valid ZST layout");
        let mut v = column_for(layout, None, None);

        assert!(v.is_empty());
        for _ in 0..3 {
            v.push_bytes(&[]);
        }
        assert_eq!(v.len(), 3);

        v.swap_remove(1);
        assert_eq!(v.len(), 2);

        v.swap_remove(0);
        v.swap_remove(0);
        assert!(v.is_empty());
    }

    #[test]
    fn zst_drop_called_for_each_logical_element() {
        let counter = Arc::new(AtomicUsize::new(0));
        let drop_counter = Arc::clone(&counter);
        let layout = Layout::from_size_align(0, 8).expect("valid aligned ZST layout");
        let drop_fn = DropFn::new(layout, move |_| {
            drop_counter.fetch_add(1, Ordering::SeqCst);
        });
        let mut v = column_for(layout, Some(drop_fn), None);

        for _ in 0..3 {
            v.push_bytes(&[]);
        }

        v.swap_remove(1);
        assert_eq!(counter.load(Ordering::SeqCst), 1);

        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn zst_clone_invokes_clone_fn_per_element() {
        let counter = Arc::new(AtomicUsize::new(0));
        let layout = Layout::from_size_align(0, 8).expect("valid aligned ZST layout");
        let clone_fn = counting_clone_fn(layout, Arc::clone(&counter));
        let mut v = column_for(layout, None, Some(clone_fn));

        for _ in 0..3 {
            v.push_bytes(&[]);
        }

        let cloned = v.clone_from();
        assert_eq!(cloned.len(), 3);
        assert_eq!(counter.load(Ordering::SeqCst), 3);
    }

    // --- swap_remove_forget_moves_last ---

    #[test]
    fn swap_remove_forget_moves_last() {
        let mut v = u32_column();
        for value in [1u32, 2, 3] {
            v.push_bytes(&value.to_ne_bytes());
        }

        v.swap_remove_forget(1);
        assert_eq!(v.len(), 2);
        assert_eq!(read_u32(v.row(0)), 1);
        assert_eq!(read_u32(v.row(1)), 3);
    }

    // --- swap_remove_forget_does_not_drop ---

    #[test]
    fn swap_remove_forget_does_not_drop() {
        let counter = Arc::new(AtomicUsize::new(0));
        let drop_counter = Arc::clone(&counter);
        let layout = Layout::new::<u32>();
        let drop_fn = DropFn::new(layout, move |_| {
            drop_counter.fetch_add(1, Ordering::SeqCst);
        });
        let mut v = column_for(layout, Some(drop_fn), None);

        for value in 0..3u32 {
            v.push_bytes(&value.to_ne_bytes());
        }

        v.swap_remove_forget(0);
        assert_eq!(counter.load(Ordering::SeqCst), 0);

        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 2);
    }

    // --- swap_remove_forget_last_element ---

    #[test]
    fn swap_remove_forget_last_element() {
        let mut v = u32_column();
        for value in [1u32, 2, 3] {
            v.push_bytes(&value.to_ne_bytes());
        }

        v.swap_remove_forget(2);
        assert_eq!(v.len(), 2);
        assert_eq!(read_u32(v.row(0)), 1);
        assert_eq!(read_u32(v.row(1)), 2);
    }

    // --- swap_remove_forget_zst ---

    #[test]
    fn swap_remove_forget_zst() {
        let layout = Layout::from_size_align(0, 1).expect("valid ZST layout");
        let mut v = column_for(layout, None, None);
        for _ in 0..3 {
            v.push_bytes(&[]);
        }
        assert_eq!(v.len(), 3);

        v.swap_remove_forget(1);
        assert_eq!(v.len(), 2);
    }

    // --- swap_remove_out_of_bounds (panic test) ---

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn swap_remove_out_of_bounds() {
        let mut v = u32_column();
        v.push_bytes(&1u32.to_ne_bytes());
        v.push_bytes(&2u32.to_ne_bytes());
        v.swap_remove(2);
    }

    #[test]
    fn rows_stay_aligned_and_intact_across_growth() {
        let layout = Layout::from_size_align(24, 64).expect("valid over-aligned row layout");
        let mut v = column_for(layout, None, None);

        for index in 0..200usize {
            let row: [u8; 24] = std::array::from_fn(|offset| ((index * 31 + offset) % 256) as u8);
            v.push_bytes(&row);
            v.assert_invariants();
        }

        for index in 0..200usize {
            let expected: [u8; 24] =
                std::array::from_fn(|offset| ((index * 31 + offset) % 256) as u8);
            assert_eq!(v.row(index), expected);
            assert_eq!(v.row(index).as_ptr().addr() % 64, 0);
        }
    }

    #[test]
    fn panicking_drop_glue_leaves_the_column_usable() {
        let counter = Arc::new(AtomicUsize::new(0));
        let drop_counter = Arc::clone(&counter);
        let layout = Layout::new::<u32>();
        let drop_fn = DropFn::new(layout, move |_| {
            let call = drop_counter.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                panic!("first drop panics");
            }
        });
        let mut v = column_for(layout, Some(drop_fn), None);
        for value in [1u32, 2, 3] {
            v.push_bytes(&value.to_ne_bytes());
        }

        let result = catch_unwind(AssertUnwindSafe(|| v.swap_remove(0)));
        assert!(result.is_err());
        assert_eq!(v.len(), 2);
        assert!(v.buf.len() >= v.live_end());

        v.push_bytes(&4u32.to_ne_bytes());
        assert_eq!(read_u32(v.row(0)), 3);
        assert_eq!(read_u32(v.row(1)), 2);
        assert_eq!(read_u32(v.row(2)), 4);
        v.assert_invariants();
    }

    #[test]
    fn empty_column_hands_out_an_aligned_base() {
        let layout = Layout::from_size_align(4, 32).expect("valid aligned row layout");
        let v = column_for(layout, None, None);
        assert_eq!(v.data_ptr().addr() % 32, 0);

        let zst_layout = Layout::from_size_align(0, 8).expect("valid aligned ZST layout");
        let mut zst = column_for(zst_layout, None, None);
        assert_eq!(zst.data_ptr().addr() % 8, 0);
        zst.push_bytes(&[]);
        assert!(zst.row(0).is_empty());
        assert_eq!(zst.row(0).as_ptr().addr() % 8, 0);
    }
}

// --- proptest_tests module ---

#[cfg(test)]
mod proptest_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn push_swap_remove_keep_len_and_alignment(
            ops in proptest::collection::vec(0u8..2, 0..64usize),
        ) {
            let mut v = ByteColumn::new(
                ComponentTypeId::next_dynamic(),
                Layout::new::<u32>(),
                None,
                None,
            );
            let mut logical_len = 0usize;

            for op in ops {
                if op == 0 {
                    v.push_bytes(&42u32.to_ne_bytes());
                    logical_len += 1;
                } else if logical_len > 0 {
                    v.swap_remove(0);
                    logical_len -= 1;
                }
                prop_assert_eq!(v.len(), logical_len);
                v.assert_invariants();
            }
        }
    }
}
