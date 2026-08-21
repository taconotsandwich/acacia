#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn adoption(local_id: u32, reference_id: u64) -> PreparedAdoption {
        PreparedAdoption {
            local_id,
            table_owner_id: 7,
            reference_id,
            concrete_type_id: 11 + u64::from(local_id),
            layout_id: 21 + u64::from(local_id),
        }
    }

    fn handle(adoption: PreparedAdoption, gc_handle: u64) -> PreparedCommitHandle {
        PreparedCommitHandle::new(
            adoption.local_id,
            gc_handle,
            adoption.table_owner_id,
            adoption.reference_id,
            adoption.concrete_type_id,
            adoption.layout_id,
        )
    }

    fn retirement(reason: RetirementReason) -> PreparedRetirement {
        PreparedRetirement {
            table_owner_id: 7,
            reference_id: 9,
            concrete_type_id: 11,
            layout_id: 13,
            gc_handle: 15,
            reason,
        }
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn canonical_transaction_bytes_and_xxh3_digests_are_frozen() {
        let table_owner = ReferenceOwnerId::new(0x0102_0304_0506_0708).unwrap();
        let payload = ReferencePayload::new(
            vec![0xaa, 0xbb, 0xcc],
            BTreeMap::from([
                ("alpha".to_owned(), vec![0x01, 0x02]),
                ("z".to_owned(), vec![0xff]),
            ]),
        );
        let adoptions = [
            PreparedAdoption {
                local_id: 1,
                table_owner_id: table_owner.get(),
                reference_id: 0x1112_1314_1516_1718,
                concrete_type_id: 0x2122_2324_2526_2728,
                layout_id: 0x3132_3334_3536_3738,
            },
            PreparedAdoption {
                local_id: 2,
                table_owner_id: table_owner.get(),
                reference_id: 0x4142_4344_4546_4748,
                concrete_type_id: 0x5152_5354_5556_5758,
                layout_id: 0x6162_6364_6566_6768,
            },
        ];
        let retirements = [PreparedRetirement {
            table_owner_id: table_owner.get(),
            reference_id: 0x7172_7374_7576_7778,
            concrete_type_id: 0x8182_8384_8586_8788,
            layout_id: 0x9192_9394_9596_9798,
            gc_handle: 0xa1a2_a3a4_a5a6_a7a8,
            reason: RetirementReason::Reload,
        }];

        let plan_bytes =
            encode_plan_bytes(table_owner, &adoptions, &retirements, &payload).unwrap();
        assert_eq!(
            hex(&plan_bytes),
            "6163616369612d7363726970742d706c616e2d763100080706050403020103000000aabbcc0200000005000000616c706861020000000102010000007a01000000ff02000000010000000807060504030201181716151413121128272625242322213837363534333231020000000807060504030201484746454443424158575655545352516867666564636261010000000807060504030201787776757473727188878685848382819897969594939291a8a7a6a5a4a3a2a103000000"
        );
        let plan_digest = hash128(&plan_bytes);
        assert_eq!(
            plan_digest,
            PlanDigest::new(0xcdc7_2c6b_bc45_b97c, 0x6fbd_f358_d738_c7d8)
        );

        let retirement_bytes = encode_retirement_ack_bytes(plan_digest, &retirements).unwrap();
        assert_eq!(
            hex(&retirement_bytes),
            "6163616369612d7363726970742d7265746972656d656e742d61636b2d7631007cb945bc6b2cc7cdd8c738d758f3bd6f010000000807060504030201787776757473727188878685848382819897969594939291a8a7a6a5a4a3a2a103000000"
        );
        assert_eq!(
            hash128(&retirement_bytes),
            PlanDigest::new(0x0a57_d056_4664_0b96, 0xc91c_2466_cd70_d3b1)
        );
        assert_eq!(
            terminal_digest(
                plan_digest,
                0x0101_0101_0101_0101,
                0x0202_0202_0202_0202,
                0x0303_0303_0303_0303,
                table_owner.get(),
                2,
                1,
            ),
            0x7b9c_d678_e265_3ccd
        );
    }

    #[test]
    fn retirement_digest_is_framed_stable_and_binds_every_field() {
        let first = retirement(RetirementReason::Sweep);
        let plan = PlanDigest::new(1, 2);
        let digest = digest_retirements(plan, &[first]).unwrap();
        assert!(!digest.is_zero());
        assert_eq!(digest, digest_retirements(plan, &[first]).unwrap());

        let mut changed = first;
        changed.reason = RetirementReason::Reload;
        assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
        changed = first;
        changed.concrete_type_id += 1;
        assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
        changed = first;
        changed.layout_id += 1;
        assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
        assert_ne!(digest, digest_retirements(plan, &[]).unwrap());
    }

    #[test]
    fn payload_digest_framing_rejects_variable_boundary_ambiguity() {
        let mut first_dynamic = BTreeMap::new();
        first_dynamic.insert("a".to_owned(), b"bc".to_vec());
        let first = ReferencePayload::new(Vec::new(), first_dynamic);
        let mut second_dynamic = BTreeMap::new();
        second_dynamic.insert("ab".to_owned(), b"c".to_vec());
        let second = ReferencePayload::new(Vec::new(), second_dynamic);

        let mut first_digest = CanonicalDigestBytes::new(b"payload-test");
        first_digest.write_payload(&first).unwrap();
        let mut second_digest = CanonicalDigestBytes::new(b"payload-test");
        second_digest.write_payload(&second).unwrap();
        assert_ne!(first_digest.finish(), second_digest.finish());
    }

    #[test]
    fn full_commit_handle_identity_and_global_aliases_are_rejected() {
        let first = adoption(1, 9);
        let second = adoption(2, 10);
        let adoptions = [first, second];
        let forbidden = BTreeSet::from([70]);
        let valid = [handle(first, 71), handle(second, 72)];
        validate_commit_handles(&adoptions, &forbidden, &valid).unwrap();

        let mut wrong_identity = valid;
        wrong_identity[0].layout_id += 1;
        assert!(matches!(
            validate_commit_handles(&adoptions, &forbidden, &wrong_identity),
            Err(PreparedTransactionError::AdoptionIdentityMismatch { local_id: 1 })
        ));

        let aliased_existing = [handle(first, 70), handle(second, 72)];
        assert!(matches!(
            validate_commit_handles(&adoptions, &forbidden, &aliased_existing),
            Err(PreparedTransactionError::InvalidAdoptionHandle {
                local_id: 1,
                handle: 70
            })
        ));

        let duplicate = [handle(first, 71), handle(second, 71)];
        assert!(matches!(
            validate_commit_handles(&adoptions, &forbidden, &duplicate),
            Err(PreparedTransactionError::InvalidAdoptionHandle {
                local_id: 2,
                handle: 71
            })
        ));
    }

    #[test]
    fn commit_validation_is_stateful_and_digest_exact() {
        let table = ScriptReferenceTable::new(Arc::new(ReferenceSchema::empty()));
        let owner = table.owner();
        let retirements = Vec::new();
        let retirement_digest = digest_retirements(PlanDigest::new(1, 2), &retirements).unwrap();
        let mut transaction = PreparedReferenceTransaction {
            base_owner: owner,
            base_revision: 0,
            staged_table: table,
            source: ReferenceMutationSource::script(5),
            source_payload: ReferencePayload::default(),
            adoptions: Vec::new(),
            retirements,
            state: PreparedTransactionState::Prepared,
            sweep_staged: true,
            digest: PlanDigest::new(1, 2),
            retirement_digest,
        };

        assert!(matches!(
            transaction.validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[]),
            Err(PreparedTransactionError::PlanNotFetched)
        ));
        transaction.mark_fetched().unwrap();
        assert!(matches!(
            transaction.validate_commit(PlanDigest::new(2, 1), retirement_digest, 0, &[]),
            Err(PreparedTransactionError::PlanDigestMismatch)
        ));
        transaction
            .validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[])
            .unwrap();
        assert_eq!(transaction.state(), PreparedTransactionState::Ready);
        assert!(matches!(
            transaction.validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[]),
            Err(PreparedTransactionError::PlanNotFetched)
        ));
    }

    #[test]
    fn validated_commit_leaves_the_retryable_transaction_fetched() {
        let table = ScriptReferenceTable::new(Arc::new(ReferenceSchema::empty()));
        let owner = table.owner();
        let retirements = Vec::new();
        let digest = PlanDigest::new(1, 2);
        let retirement_digest = digest_retirements(digest, &retirements).unwrap();
        let mut transaction = PreparedReferenceTransaction {
            base_owner: owner,
            base_revision: 0,
            staged_table: table,
            source: ReferenceMutationSource::script(5),
            source_payload: ReferencePayload::default(),
            adoptions: Vec::new(),
            retirements,
            state: PreparedTransactionState::Prepared,
            sweep_staged: true,
            digest,
            retirement_digest,
        };
        transaction.mark_fetched().unwrap();

        let validated = transaction
            .validated_commit(digest, retirement_digest, 0, &[])
            .unwrap();

        assert_eq!(transaction.state(), PreparedTransactionState::Fetched);
        assert_eq!(validated.state(), PreparedTransactionState::Ready);
        assert!(transaction
            .validated_commit(digest, retirement_digest, 0, &[])
            .is_ok());
    }

    #[test]
    fn terminal_receipt_digest_is_nonzero_and_revision_sensitive() {
        let plan = PlanDigest::new(1, 2);
        let first = terminal_digest(plan, 3, 4, 5, 6, 7, 8);
        assert_ne!(first, 0);
        assert_ne!(first, terminal_digest(plan, 4, 4, 5, 6, 7, 8));
    }
}
