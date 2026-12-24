extern crate std;

use core::fmt::Debug;

use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger, MockAuth, MockAuthInvoke},
    Address, Env, Event, IntoVal, String,
};

use crate::{
    Error, Plan, PlanContract, PlanContractClient, PlanCreated, PlanDeactivated,
    PlanDescriptionUpdated, PlanReactivated, RegistryLinked, MAX_DESCRIPTION_LEN, MAX_NAME_LEN,
    MAX_PAGE_SIZE,
};

const AMOUNT: i128 = 500;
const INTERVAL: u32 = 17_280;
const CAP: i128 = 12 * AMOUNT;

struct Setup {
    env: Env,
    client: PlanContractClient<'static>,
    admin: Address,
    merchant: Address,
    token: Address,
}

impl Setup {
    fn new() -> Self {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().set_sequence_number(1_000);
        let admin = Address::generate(&env);
        let merchant = Address::generate(&env);
        let token = Address::generate(&env);
        let client = PlanContractClient::new(&env, &env.register(PlanContract, ()));
        client.initialize(&admin);
        Setup {
            env,
            client,
            admin,
            merchant,
            token,
        }
    }

    fn name(&self, s: &str) -> String {
        String::from_str(&self.env, s)
    }

    fn create(&self, merchant: &Address, name: &str) -> u64 {
        self.create_with_description(merchant, name, None)
    }

    fn create_with_description(
        &self,
        merchant: &Address,
        name: &str,
        description: Option<&str>,
    ) -> u64 {
        self.client.create_plan(
            merchant,
            &self.name(name),
            &self.token,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &description.map(|d| self.name(d)),
        )
    }

    /// Assert create_plan with these terms fails with exactly `expected`.
    fn expect_create_err(
        &self,
        name: &str,
        amount: i128,
        interval: u32,
        cap: i128,
        expected: Error,
    ) {
        expect_err(
            self.client.try_create_plan(
                &self.merchant,
                &self.name(name),
                &self.token,
                &amount,
                &interval,
                &cap,
                &None,
            ),
            expected,
        );
    }
}

fn expect_err<T: Debug, C: Debug, I: Debug>(
    result: Result<Result<T, C>, Result<Error, I>>,
    expected: Error,
) {
    match result {
        Err(Ok(actual)) => assert_eq!(actual, expected),
        Err(Err(host)) => panic!("expected {expected:?}, got host error {host:?}"),
        Ok(value) => panic!("expected {expected:?}, but the call succeeded with {value:?}"),
    }
}

fn ids(plans: soroban_sdk::Vec<Plan>) -> std::vec::Vec<u64> {
    plans.iter().map(|p| p.id).collect()
}

#[test]
fn initialize_twice_is_rejected() {
    let s = Setup::new();
    expect_err(s.client.try_initialize(&s.admin), Error::AlreadyInitialized);
}

#[test]
fn create_plan_before_initialize_is_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let client = PlanContractClient::new(&env, &env.register(PlanContract, ()));
    expect_err(
        client.try_create_plan(
            &Address::generate(&env),
            &String::from_str(&env, "Pro"),
            &Address::generate(&env),
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &None,
        ),
        Error::NotInitialized,
    );
}

#[test]
fn create_plan_stores_every_field() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro monthly");
    assert_eq!(
        s.client.get_plan(&id),
        Plan {
            id,
            merchant: s.merchant.clone(),
            name: s.name("Pro monthly"),
            token: s.token.clone(),
            amount_per_period: AMOUNT,
            interval_ledgers: INTERVAL,
            default_cap: CAP,
            active: true,
            created_at: 1_000,
            description: None,
            subscriber_count: 0,
        }
    );
}

#[test]
fn plan_ids_start_at_one_and_increment() {
    let s = Setup::new();
    assert_eq!(s.create(&s.merchant, "A"), 1);
    assert_eq!(s.create(&s.merchant, "B"), 2);
    assert_eq!(s.create(&Address::generate(&s.env), "C"), 3);
}

#[test]
fn create_plan_requires_the_merchants_signature() {
    let s = Setup::new();
    let impostor = Address::generate(&s.env);
    let name = s.name("Pro");
    let result = s
        .client
        .mock_auths(&[MockAuth {
            address: &impostor,
            invoke: &MockAuthInvoke {
                contract: &s.client.address,
                fn_name: "create_plan",
                args: (
                    s.merchant.clone(),
                    name.clone(),
                    s.token.clone(),
                    AMOUNT,
                    INTERVAL,
                    CAP,
                    Option::<String>::None,
                )
                    .into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_create_plan(
            &s.merchant,
            &name,
            &s.token,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &None,
        );
    assert!(result.is_err());
}

#[test]
fn create_plan_rejects_an_empty_or_oversized_name() {
    let s = Setup::new();
    s.expect_create_err("", AMOUNT, INTERVAL, CAP, Error::InvalidName);
    let too_long = "x".repeat(MAX_NAME_LEN as usize + 1);
    s.expect_create_err(&too_long, AMOUNT, INTERVAL, CAP, Error::InvalidName);
}

#[test]
fn create_plan_accepts_a_name_of_exactly_the_maximum_length() {
    let s = Setup::new();
    let longest = "x".repeat(MAX_NAME_LEN as usize);
    let id = s.create(&s.merchant, &longest);
    assert_eq!(s.client.get_plan(&id).name.len(), MAX_NAME_LEN);
}

#[test]
fn create_plan_stores_and_emits_a_description() {
    let s = Setup::new();
    let id = s.create_with_description(&s.merchant, "Pro", Some("All the pro features"));
    // Capture events right after the call; later calls replace the event buffer.
    let events = s.env.events().all().filter_by_contract(&s.client.address);
    assert_eq!(
        s.client.get_plan(&id).description,
        Some(s.name("All the pro features"))
    );
    let expected = PlanCreated {
        plan_id: id,
        merchant: s.merchant.clone(),
        name: s.name("Pro"),
        token: s.token.clone(),
        amount_per_period: AMOUNT,
        interval_ledgers: INTERVAL,
        default_cap: CAP,
        created_at: 1_000,
        description: Some(s.name("All the pro features")),
    };
    assert_eq!(
        events,
        [expected.to_xdr(&s.env, &s.client.address)]
    );
}

#[test]
fn create_plan_accepts_a_description_of_exactly_the_maximum_length() {
    let s = Setup::new();
    let longest = "x".repeat(MAX_DESCRIPTION_LEN as usize);
    let id = s.create_with_description(&s.merchant, "Pro", Some(&longest));
    assert_eq!(
        s.client.get_plan(&id).description.unwrap().len(),
        MAX_DESCRIPTION_LEN
    );
}

#[test]
fn create_plan_rejects_an_oversized_description() {
    let s = Setup::new();
    let too_long = "x".repeat(MAX_DESCRIPTION_LEN as usize + 1);
    expect_err(
        s.client.try_create_plan(
            &s.merchant,
            &s.name("Pro"),
            &s.token,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &Some(s.name(&too_long)),
        ),
        Error::InvalidDescription,
    );
}

#[test]
fn create_plan_description_length_is_measured_in_bytes_not_characters() {
    let s = Setup::new();

    // Table of (description, expected outcome). `é` is 2 bytes in UTF-8, so
    // these two multi-byte cases are the ones that would behave differently
    // if the real validation measured `.chars().count()` instead of the
    // real `.len()` (bytes): 128 "é"s is exactly 256 bytes (128 chars), and
    // 129 "é"s is 258 bytes (129 chars) -- still far under 256 *chars*, so
    // a char-counting bug would wrongly accept it, while the real
    // byte-based check must reject it.
    let cases = [
        (std::string::String::new(), true),
        ("x".repeat(MAX_DESCRIPTION_LEN as usize), true),
        ("x".repeat(MAX_DESCRIPTION_LEN as usize + 1), false),
        ("é".repeat(128), true),
        ("é".repeat(129), false),
    ];

    for (desc, should_succeed) in &cases {
        let result = s.client.try_create_plan(
            &s.merchant,
            &s.name("Pro"),
            &s.token,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &Some(s.name(desc.as_str())),
        );
        if *should_succeed {
            match result {
                Ok(Ok(id)) => assert_eq!(
                    s.client.get_plan(&id).description,
                    Some(s.name(desc.as_str())),
                    "description of {} bytes should have been accepted",
                    desc.len(),
                ),
                other => panic!(
                    "description of {} bytes should have been accepted, got {other:?}",
                    desc.len(),
                ),
            }
        } else {
            expect_err(result, Error::InvalidDescription);
        }
    }
}

#[test]
fn create_plan_accepts_no_description_at_all() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    assert_eq!(s.client.get_plan(&id).description, None);
}

#[test]
fn the_merchant_can_update_the_plan_description() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    s.client
        .set_plan_description(&s.merchant, &id, &Some(s.name("Now with more")));
    let events = s.env.events().all().filter_by_contract(&s.client.address);
    assert_eq!(
        s.client.get_plan(&id).description,
        Some(s.name("Now with more"))
    );
    let expected = PlanDescriptionUpdated {
        plan_id: id,
        merchant: s.merchant.clone(),
        description: Some(s.name("Now with more")),
    };
    assert_eq!(
        events,
        [expected.to_xdr(&s.env, &s.client.address)]
    );
}

#[test]
fn another_merchant_cannot_update_a_plan_description() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    let rival = Address::generate(&s.env);
    expect_err(
        s.client
            .try_set_plan_description(&rival, &id, &Some(s.name("Hijacked"))),
        Error::NotPlanMerchant,
    );
    assert_eq!(s.client.get_plan(&id).description, None);
}

#[test]
fn set_plan_description_rejects_an_oversized_description() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    let too_long = "x".repeat(MAX_DESCRIPTION_LEN as usize + 1);
    expect_err(
        s.client
            .try_set_plan_description(&s.merchant, &id, &Some(s.name(&too_long))),
        Error::InvalidDescription,
    );
}

#[test]
fn create_plan_rejects_a_non_positive_amount() {
    let s = Setup::new();
    for amount in [0, -1] {
        s.expect_create_err("Pro", amount, INTERVAL, CAP, Error::InvalidAmount);
    }
}

#[test]
fn create_plan_rejects_a_zero_interval() {
    let s = Setup::new();
    s.expect_create_err("Pro", AMOUNT, 0, CAP, Error::InvalidInterval);
}

#[test]
fn create_plan_rejects_a_default_cap_below_one_period() {
    let s = Setup::new();
    s.expect_create_err("Pro", AMOUNT, INTERVAL, AMOUNT - 1, Error::InvalidCap);
}

#[test]
fn a_default_cap_that_is_not_a_whole_multiple_is_accepted() {
    // amount 10, cap 15: one charge fits, the 5 left over can never be charged.
    let s = Setup::new();
    let id = s
        .client
        .create_plan(&s.merchant, &s.name("Pro"), &s.token, &10, &INTERVAL, &15, &None);
    assert_eq!(s.client.get_plan(&id).default_cap, 15);
}

#[test]
fn the_merchant_can_deactivate_their_plan() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    s.client.deactivate_plan(&s.merchant, &id);
    assert!(!s.client.get_plan(&id).active);
}

#[test]
fn another_merchant_cannot_deactivate_a_plan() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    let rival = Address::generate(&s.env);
    expect_err(
        s.client.try_deactivate_plan(&rival, &id),
        Error::NotPlanMerchant,
    );
    assert!(s.client.get_plan(&id).active);
}

#[test]
fn deactivate_requires_the_merchants_signature() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    let result = s
        .client
        .mock_auths(&[MockAuth {
            address: &s.admin,
            invoke: &MockAuthInvoke {
                contract: &s.client.address,
                fn_name: "deactivate_plan",
                args: (s.merchant.clone(), id).into_val(&s.env),
                sub_invokes: &[],
            },
        }])
        .try_deactivate_plan(&s.merchant, &id);
    assert!(result.is_err());
    assert!(s.client.get_plan(&id).active);
}

#[test]
fn deactivating_twice_is_rejected() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    s.client.deactivate_plan(&s.merchant, &id);
    expect_err(
        s.client.try_deactivate_plan(&s.merchant, &id),
        Error::PlanAlreadyInactive,
    );
}

#[test]
fn the_merchant_can_reactivate_their_plan() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    s.client.deactivate_plan(&s.merchant, &id);
    assert!(!s.client.get_plan(&id).active);

    s.client.reactivate_plan(&s.merchant, &id);
    assert!(s.client.get_plan(&id).active);
    assert_eq!(s.client.get_plan(&id).id, id);
}

#[test]
fn another_merchant_cannot_reactivate_a_plan() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    s.client.deactivate_plan(&s.merchant, &id);
    let rival = Address::generate(&s.env);
    expect_err(
        s.client.try_reactivate_plan(&rival, &id),
        Error::NotPlanMerchant,
    );
    assert!(!s.client.get_plan(&id).active);
}

#[test]
fn reactivating_an_active_plan_is_rejected() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    expect_err(
        s.client.try_reactivate_plan(&s.merchant, &id),
        Error::PlanAlreadyActive,
    );
    assert!(s.client.get_plan(&id).active);
}

#[test]
fn reactivate_plan_emits_plan_reactivated() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    s.client.deactivate_plan(&s.merchant, &id);
    s.client.reactivate_plan(&s.merchant, &id);
    let expected = PlanReactivated {
        plan_id: id,
        merchant: s.merchant.clone(),
    };
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.client.address),
        [expected.to_xdr(&s.env, &s.client.address)]
    );
}

#[test]
fn unknown_plans_are_not_found() {
    let s = Setup::new();
    expect_err(s.client.try_get_plan(&9), Error::PlanNotFound);
    expect_err(
        s.client.try_deactivate_plan(&s.merchant, &9),
        Error::PlanNotFound,
    );
    expect_err(
        s.client.try_reactivate_plan(&s.merchant, &9),
        Error::PlanNotFound,
    );
}

#[test]
fn get_plans_by_merchant_lists_only_theirs_including_inactive() {
    let s = Setup::new();
    let other = Address::generate(&s.env);
    let a = s.create(&s.merchant, "A");
    let b = s.create(&other, "B");
    let c = s.create(&s.merchant, "C");
    s.client.deactivate_plan(&s.merchant, &a);

    assert_eq!(ids(s.client.get_plans_by_merchant(&s.merchant)), [a, c]);
    assert_eq!(ids(s.client.get_plans_by_merchant(&other)), [b]);
    assert!(s
        .client
        .get_plans_by_merchant(&Address::generate(&s.env))
        .is_empty());
}

#[test]
fn get_active_plans_excludes_deactivated_plans() {
    let s = Setup::new();
    let other = Address::generate(&s.env);
    let a = s.create(&s.merchant, "A");
    let b = s.create(&other, "B");
    let c = s.create(&s.merchant, "C");
    assert_eq!(ids(s.client.get_active_plans()), [a, b, c]);

    s.client.deactivate_plan(&other, &b);
    assert_eq!(ids(s.client.get_active_plans()), [a, c]);
}

#[test]
fn create_plan_emits_plan_created() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    let expected = PlanCreated {
        plan_id: id,
        merchant: s.merchant.clone(),
        name: s.name("Pro"),
        token: s.token.clone(),
        amount_per_period: AMOUNT,
        interval_ledgers: INTERVAL,
        default_cap: CAP,
        created_at: 1_000,
        description: None,
    };
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.client.address),
        [expected.to_xdr(&s.env, &s.client.address)]
    );
}

#[test]
fn plan_created_event_records_the_creation_ledger() {
    let s = Setup::new();
    s.env.ledger().set_sequence_number(4_242);
    let id = s.create(&s.merchant, "Pro");
    let expected = PlanCreated {
        plan_id: id,
        merchant: s.merchant.clone(),
        name: s.name("Pro"),
        token: s.token.clone(),
        amount_per_period: AMOUNT,
        interval_ledgers: INTERVAL,
        default_cap: CAP,
        created_at: 4_242,
        description: None,
    };
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.client.address),
        [expected.to_xdr(&s.env, &s.client.address)]
    );
}

#[test]
fn set_registry_emits_registry_linked_with_the_linked_address() {
    let s = Setup::new();
    let registry = Address::generate(&s.env);
    s.client.set_registry(&s.admin, &registry);
    let expected = RegistryLinked {
        admin: s.admin.clone(),
        registry: registry.clone(),
    };
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.client.address),
        [expected.to_xdr(&s.env, &s.client.address)]
    );
    assert_eq!(s.client.get_registry(), Some(registry));
}

#[test]
fn a_rejected_set_registry_emits_no_event() {
    let s = Setup::new();
    let registry = Address::generate(&s.env);
    s.client.set_registry(&s.admin, &registry);
    expect_err(
        s.client
            .try_set_registry(&s.admin, &Address::generate(&s.env)),
        Error::AlreadyConfigured,
    );
    assert!(s.env.events().all().filter_by_contract(&s.client.address) == std::vec::Vec::new());
}

#[test]
fn deactivate_plan_emits_plan_deactivated() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    s.client.deactivate_plan(&s.merchant, &id);
    let expected = PlanDeactivated {
        plan_id: id,
        merchant: s.merchant.clone(),
    };
    assert_eq!(
        s.env.events().all().filter_by_contract(&s.client.address),
        [expected.to_xdr(&s.env, &s.client.address)]
    );
}

#[test]
fn get_admin_returns_the_admin_after_initialization() {
    let s = Setup::new();
    assert_eq!(s.client.get_admin(), s.admin);
}

#[test]
fn get_admin_fails_before_initialization() {
    let env = Env::default();
    env.mock_all_auths();
    let client = PlanContractClient::new(&env, &env.register(PlanContract, ()));
    expect_err(client.try_get_admin(), Error::NotInitialized);
}

#[test]
fn version_is_1() {
    let s = Setup::new();
    assert_eq!(s.client.version(), 1);
}

#[test]
fn get_plan_count_returns_zero_when_empty() {
    let s = Setup::new();
    let token = Address::generate(&s.env);
    assert_eq!(s.client.get_plan_count(&token), 0);
}

#[test]
fn get_plan_count_is_zero_for_a_fresh_contract_and_unused_token() {
    let s = Setup::new();
    let unused = Address::generate(&s.env);
    assert_eq!(s.client.get_plan_count(&unused), 0);
}

#[test]
fn get_plan_count_tracks_each_token_independently() {
    let s = Setup::new();
    let other_token = Address::generate(&s.env);

    for name in ["A", "B", "C"] {
        s.client.create_plan(
            &s.merchant,
            &s.name(name),
            &s.token,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &None,
        );
    }
    for name in ["D", "E"] {
        s.client.create_plan(
            &s.merchant,
            &s.name(name),
            &other_token,
            &AMOUNT,
            &INTERVAL,
            &CAP,
            &None,
        );
    }

    assert_eq!(s.client.get_plan_count(&s.token), 3);
    assert_eq!(s.client.get_plan_count(&other_token), 2);
}

#[test]
fn get_plan_count_is_unchanged_by_deactivation() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "A");
    s.create(&s.merchant, "B");
    assert_eq!(s.client.get_plan_count(&s.token), 2);

    s.client.deactivate_plan(&s.merchant, &id);
    assert_eq!(s.client.get_plan_count(&s.token), 2);
}

#[test]
fn get_plan_count_increments_on_creation() {
    let s = Setup::new();
    assert_eq!(s.client.get_plan_count(&s.token), 0);

    s.create(&s.merchant, "A");
    assert_eq!(s.client.get_plan_count(&s.token), 1);

    s.create(&s.merchant, "B");
    assert_eq!(s.client.get_plan_count(&s.token), 2);
}

#[test]
fn get_plan_count_ignores_plans_for_other_tokens() {
    let s = Setup::new();
    let other_token = Address::generate(&s.env);

    let _id1 = s.client.create_plan(
        &s.merchant,
        &s.name("A"),
        &s.token,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &None,
    );
    let _id2 = s.client.create_plan(
        &s.merchant,
        &s.name("B"),
        &other_token,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &None,
    );

    assert_eq!(s.client.get_plan_count(&s.token), 1);
    assert_eq!(s.client.get_plan_count(&other_token), 1);
}

#[test]
fn get_active_plans_page_returns_the_first_n_plans() {
    let s = Setup::new();
    let a = s.create(&s.merchant, "A");
    let b = s.create(&s.merchant, "B");
    let c = s.create(&s.merchant, "C");
    let d = s.create(&s.merchant, "D");

    let (next, page) = s.client.get_active_plans_page(&0, &2);
    assert_eq!(ids(page), [a, b]);
    assert_eq!(next, 2);

    let (next2, page2) = s.client.get_active_plans_page(&next, &2);
    assert_eq!(ids(page2), [c, d]);
    assert_eq!(next2, u32::MAX);
}

#[test]
fn get_active_plans_page_beyond_the_end_is_empty() {
    let s = Setup::new();
    s.create(&s.merchant, "A");
    s.create(&s.merchant, "B");
    let empty: std::vec::Vec<u64> = std::vec::Vec::new();
    let (next, page) = s.client.get_active_plans_page(&2, &2);
    assert_eq!(ids(page), empty);
    assert_eq!(next, u32::MAX);
    let (next2, page2) = s.client.get_active_plans_page(&100, &2);
    assert_eq!(ids(page2), empty);
    assert_eq!(next2, u32::MAX);
}

#[test]
fn get_active_plans_page_rejects_an_invalid_limit() {
    let s = Setup::new();
    s.create(&s.merchant, "A");
    expect_err(
        s.client.try_get_active_plans_page(&0, &0),
        Error::InvalidPageSize,
    );
    expect_err(
        s.client
            .try_get_active_plans_page(&0, &(MAX_PAGE_SIZE + 1)),
        Error::InvalidPageSize,
    );
}

#[test]
fn get_active_plans_page_cursor_skips_inactive_plans_correctly() {
    let s = Setup::new();
    // Create 5 plans: A, B, C, D, E; deactivate B and D (positions 1 and 3).
    let a = s.create(&s.merchant, "A");
    let b = s.create(&s.merchant, "B");
    let c = s.create(&s.merchant, "C");
    let d = s.create(&s.merchant, "D");
    let e = s.create(&s.merchant, "E");
    s.client.deactivate_plan(&s.merchant, &b);
    s.client.deactivate_plan(&s.merchant, &d);

    // All-plans positions: 0=A(active), 1=B(inactive), 2=C(active), 3=D(inactive), 4=E(active)
    // Page 1: start=0, limit=2 -> returns A(0) and C(2), next_start=3 (position after C)
    let (next, page) = s.client.get_active_plans_page(&0, &2);
    assert_eq!(ids(page), [a, c]);
    assert_eq!(next, 3);

    // Page 2: start=3 (from cursor), limit=2 -> D is inactive, E is active -> returns E(4), next=MAX
    let (next2, page2) = s.client.get_active_plans_page(&next, &2);
    assert_eq!(ids(page2), [e]);
    assert_eq!(next2, u32::MAX);

    // Using next by-active-count (naive approach) would give start=0+2=2.
    // start=2 -> scans from C(active), D(inactive), E(active) = [C, E], missing A was already seen.
    // But if the caller naively advances start by number_returned=2: start=2 returns [C,E].
    // That would duplicate C, proving the cursor is necessary.
    let (_, naive_page) = s.client.get_active_plans_page(&2, &2);
    assert_eq!(ids(naive_page), [c, e]); // C appears again: naive advance is wrong
    let _ = (b, d);
}

#[test]
fn get_active_plans_by_merchant_filters_out_deactivated_plans() {
    let s = Setup::new();
    let a = s.create(&s.merchant, "A");
    let b = s.create(&s.merchant, "B");
    let c = s.create(&s.merchant, "C");
    let d = s.create(&s.merchant, "D");
    let e = s.create(&s.merchant, "E");
    s.client.deactivate_plan(&s.merchant, &b);
    s.client.deactivate_plan(&s.merchant, &d);

    assert_eq!(ids(s.client.get_active_plans_by_merchant(&s.merchant)), [a, c, e]);
    assert_eq!(
        ids(s.client.get_plans_by_merchant(&s.merchant)),
        [a, b, c, d, e]
    );
}

#[test]
fn get_plans_by_merchant_page_returns_the_requested_slice() {
    let s = Setup::new();
    let a = s.create(&s.merchant, "A");
    let b = s.create(&s.merchant, "B");
    let c = s.create(&s.merchant, "C");
    let d = s.create(&s.merchant, "D");
    let e = s.create(&s.merchant, "E");
    s.client.deactivate_plan(&s.merchant, &b);
    s.client.deactivate_plan(&s.merchant, &d);

    assert_eq!(ids(s.client.get_plans_by_merchant_page(&s.merchant, &0, &2)), [a, b]);
    assert_eq!(ids(s.client.get_plans_by_merchant_page(&s.merchant, &2, &2)), [c, d]);
    assert_eq!(ids(s.client.get_plans_by_merchant_page(&s.merchant, &4, &2)), [e]);
    let empty: std::vec::Vec<u64> = std::vec::Vec::new();
    assert_eq!(ids(s.client.get_plans_by_merchant_page(&s.merchant, &5, &2)), empty);
    expect_err(
        s.client.try_get_plans_by_merchant_page(&s.merchant, &0, &0),
        Error::InvalidPageSize,
    );
}

#[test]
fn get_active_plans_by_merchant_page_returns_only_active_plans() {
    let s = Setup::new();
    let a = s.create(&s.merchant, "A");
    let b = s.create(&s.merchant, "B");
    let c = s.create(&s.merchant, "C");
    let d = s.create(&s.merchant, "D");
    let e = s.create(&s.merchant, "E");
    s.client.deactivate_plan(&s.merchant, &b);
    s.client.deactivate_plan(&s.merchant, &d);

    assert_eq!(
        ids(s.client.get_active_plans_by_merchant_page(&s.merchant, &0, &2)),
        [a, c]
    );
    assert_eq!(
        ids(s.client.get_active_plans_by_merchant_page(&s.merchant, &3, &2)),
        [e]
    );
    let empty: std::vec::Vec<u64> = std::vec::Vec::new();
    assert_eq!(
        ids(s.client.get_active_plans_by_merchant_page(&s.merchant, &5, &2)),
        empty
    );
}

#[test]
fn get_active_plans_by_merchant_page_rejects_an_invalid_limit() {
    let s = Setup::new();
    s.create(&s.merchant, "A");
    expect_err(
        s.client
            .try_get_active_plans_by_merchant_page(&s.merchant, &0, &0),
        Error::InvalidPageSize,
    );
    expect_err(
        s.client
            .try_get_active_plans_by_merchant_page(&s.merchant, &0, &(MAX_PAGE_SIZE + 1)),
        Error::InvalidPageSize,
    );
}

#[test]
fn get_plans_by_token_returns_empty_when_none() {
    let s = Setup::new();
    let token = Address::generate(&s.env);
    assert!(s.client.get_plans_by_token(&token, &0, &10).is_empty());
}

#[test]
fn get_plans_by_token_returns_empty_for_an_empty_index_at_any_offset() {
    let s = Setup::new();
    let token = Address::generate(&s.env);
    assert!(s.client.get_plans_by_token(&token, &0, &10).is_empty());
    assert!(s.client.get_plans_by_token(&token, &1, &10).is_empty());
    assert!(s.client.get_plans_by_token(&token, &100, &10).is_empty());
}

#[test]
fn get_plans_by_token_returns_empty_when_offset_equals_len() {
    let s = Setup::new();
    s.create(&s.merchant, "A");
    s.create(&s.merchant, "B");
    assert!(s.client.get_plans_by_token(&s.token, &2, &10).is_empty());
}

#[test]
fn get_plans_by_token_returns_empty_when_offset_exceeds_len() {
    let s = Setup::new();
    s.create(&s.merchant, "A");
    s.create(&s.merchant, "B");
    assert!(s.client.get_plans_by_token(&s.token, &3, &10).is_empty());
    assert!(s.client.get_plans_by_token(&s.token, &1_000, &10).is_empty());
}

#[test]
fn get_plans_by_token_returns_plans_in_creation_order() {
    let s = Setup::new();
    let a = s.create(&s.merchant, "A");
    let b = s.create(&s.merchant, "B");
    let c = s.create(&s.merchant, "C");

    let all = s.client.get_plans_by_token(&s.token, &0, &10);
    assert_eq!(ids(all), [a, b, c]);
}

#[test]
fn get_plans_by_token_respects_offset_and_limit() {
    let s = Setup::new();
    let a = s.create(&s.merchant, "A");
    let b = s.create(&s.merchant, "B");
    let c = s.create(&s.merchant, "C");
    let d = s.create(&s.merchant, "D");

    assert_eq!(ids(s.client.get_plans_by_token(&s.token, &0, &2)), [a, b]);
    assert_eq!(ids(s.client.get_plans_by_token(&s.token, &1, &2)), [b, c]);
    assert_eq!(ids(s.client.get_plans_by_token(&s.token, &2, &2)), [c, d]);
    assert_eq!(ids(s.client.get_plans_by_token(&s.token, &3, &2)), [d]);
    let empty: std::vec::Vec<u64> = std::vec::Vec::new();
    assert_eq!(ids(s.client.get_plans_by_token(&s.token, &4, &2)), empty);
}

#[test]
fn get_plans_by_token_rejects_an_invalid_limit() {
    let s = Setup::new();
    s.create(&s.merchant, "A");
    expect_err(
        s.client.try_get_plans_by_token(&s.token, &0, &0),
        Error::InvalidPageSize,
    );
    expect_err(
        s.client
            .try_get_plans_by_token(&s.token, &0, &(MAX_PAGE_SIZE + 1)),
        Error::InvalidPageSize,
    );
}

#[test]
fn get_plans_by_token_only_includes_plans_for_that_token() {
    let s = Setup::new();
    let other_token = Address::generate(&s.env);

    let a = s.create(&s.merchant, "A");
    let b = s.client.create_plan(
        &s.merchant,
        &s.name("B"),
        &other_token,
        &AMOUNT,
        &INTERVAL,
        &CAP,
        &None,
    );
    let c = s.create(&s.merchant, "C");

    assert_eq!(ids(s.client.get_plans_by_token(&s.token, &0, &10)), [a, c]);
    assert_eq!(ids(s.client.get_plans_by_token(&other_token, &0, &10)), [b]);
}

#[test]
fn get_registry_is_none_before_it_is_set() {
    let s = Setup::new();
    assert_eq!(s.client.get_registry(), None);
}

#[test]
fn update_plan_description_sets_updates_and_clears() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "A");
    assert_eq!(s.client.get_plan(&id).description, None);

    let uri = s.name("https://example.com/terms");
    s.client
        .update_plan_description(&s.merchant, &id, &Some(uri.clone()));
    assert_eq!(s.client.get_plan(&id).description, Some(uri));

    let new_uri = s.name("https://example.com/terms-v2");
    s.client
        .update_plan_description(&s.merchant, &id, &Some(new_uri.clone()));
    assert_eq!(s.client.get_plan(&id).description, Some(new_uri));

    s.client.update_plan_description(&s.merchant, &id, &None);
    assert_eq!(s.client.get_plan(&id).description, None);
}

#[test]
fn update_plan_description_rejects_non_merchant() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "A");
    let other = Address::generate(&s.env);

    let result = s.client.try_update_plan_description(
        &other,
        &id,
        &Some(s.name("https://example.com/terms")),
    );
    assert_eq!(result, Err(Ok(Error::NotPlanMerchant)));
}

#[test]
fn update_plan_description_rejects_too_long_description() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "A");
    let long = String::from_str(&s.env, &"x".repeat(257));

    let result = s
        .client
        .try_update_plan_description(&s.merchant, &id, &Some(long));
    assert_eq!(result, Err(Ok(Error::InvalidDescription)));
}

#[test]
fn update_plan_description_length_is_measured_in_bytes_not_characters() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "A");

    // Same boundary and multi-byte cases as
    // `create_plan_description_length_is_measured_in_bytes_not_characters`,
    // exercised here against `update_plan_description` instead, since it
    // enforces `MAX_DESCRIPTION_LEN` with its own separate check.
    let cases = [
        (std::string::String::new(), true),
        ("x".repeat(MAX_DESCRIPTION_LEN as usize), true),
        ("x".repeat(MAX_DESCRIPTION_LEN as usize + 1), false),
        ("é".repeat(128), true),
        ("é".repeat(129), false),
    ];

    for (desc, should_succeed) in &cases {
        let result = s.client.try_update_plan_description(
            &s.merchant,
            &id,
            &Some(s.name(desc.as_str())),
        );
        if *should_succeed {
            match result {
                Ok(Ok(())) => assert_eq!(
                    s.client.get_plan(&id).description,
                    Some(s.name(desc.as_str())),
                    "description of {} bytes should have been accepted",
                    desc.len(),
                ),
                other => panic!(
                    "description of {} bytes should have been accepted, got {other:?}",
                    desc.len(),
                ),
            }
        } else {
            let before = s.client.get_plan(&id).description;
            expect_err(result, Error::InvalidDescription);
            assert_eq!(
                s.client.get_plan(&id).description,
                before,
                "a rejected update must leave the existing description untouched"
            );
        }
    }
}

#[test]
fn get_plan_subscriber_count_is_zero_for_a_fresh_plan() {
    let s = Setup::new();
    let id = s.create(&s.merchant, "Pro");
    assert_eq!(s.client.get_plan_subscriber_count(&id), 0);
}

#[test]
fn get_plan_subscriber_count_fails_for_an_unknown_plan() {
    let s = Setup::new();
    expect_err(
        s.client.try_get_plan_subscriber_count(&9),
        Error::PlanNotFound,
    );
}
