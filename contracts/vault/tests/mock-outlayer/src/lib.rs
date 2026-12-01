//! OutLayer for the vault's sandbox tests. `request_execution` takes OutLayer's arguments
//! and answers in the same call: with the answer a test set, with `null` (a failed run), or
//! by panicking, which is OutLayer refusing at its door (NEAR then returns the deposit to the
//! caller). Like OutLayer, it keeps a fixed charge and pays the rest to `payer_account_id`.
//! Real OutLayer answers later, through yield and resume; that path is tested on testnet.

use near_sdk::serde_json::Value;
use near_sdk::{env, near, require, AccountId, NearToken, PanicOnDefault, Promise};

/// What a run costs here: about what OutLayer charged in B6.
pub const CHARGE: NearToken = NearToken::from_micronear(1_200);

#[near(contract_state)]
#[derive(PanicOnDefault)]
pub struct MockOutlayer {
    answer: String,
    refuse: bool,
    last_request: String,
    requests: u32,
}

#[near]
impl MockOutlayer {
    #[init]
    pub fn new() -> Self {
        Self { answer: "null".into(), refuse: false, last_request: String::new(), requests: 0 }
    }

    /// `answer` is the program's stdout: a JSON value, `null` for a failed run.
    pub fn set_answer(&mut self, answer: String, refuse: bool) {
        self.answer = answer;
        self.refuse = refuse;
    }

    #[payable]
    #[allow(clippy::too_many_arguments)]
    pub fn request_execution(
        &mut self,
        source: Value,
        resource_limits: Value,
        input_data: String,
        secrets_ref: Option<Value>,
        response_format: String,
        payer_account_id: Option<AccountId>,
        params: Option<Value>,
    ) -> Value {
        require!(!self.refuse, "refused: the deposit doesn't cover these limits");
        self.requests += 1;
        self.last_request = near_sdk::serde_json::json!({
            "source": source, "resource_limits": resource_limits, "input_data": input_data,
            "secrets_ref": secrets_ref, "response_format": response_format,
            "payer_account_id": payer_account_id, "params": params,
            "attached": env::attached_deposit().as_yoctonear().to_string(),
            "predecessor": env::predecessor_account_id(),
        })
        .to_string();
        let refund = env::attached_deposit().saturating_sub(CHARGE);
        if let Some(payer) = payer_account_id {
            if !refund.is_zero() {
                Promise::new(payer).transfer(refund).detach();
            }
        }
        near_sdk::serde_json::from_str(&self.answer).unwrap_or(Value::Null)
    }

    pub fn get_last_request(&self) -> String {
        self.last_request.clone()
    }

    pub fn get_requests(&self) -> u32 {
        self.requests
    }
}
