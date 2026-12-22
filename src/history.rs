use crate::lnbits::extension::{host, scheduler};
use crate::{Error, Outcome};
use serde::{Deserialize, Serialize};
use serde_json::json;

const DAY: u64 = 86_400;
const DAYS: usize = 30;

#[derive(Clone, Serialize, Deserialize)]
pub struct History {
    pub updated: u64,
    pub sats: [i64; DAYS],
}

pub fn refresh(wallet_id: &str, now: u64) -> Outcome<History> {
    let start = (now / DAY - (DAYS - 1) as u64) * DAY;
    let wallet = host::WalletRequest {
        wallet_id: wallet_id.to_owned(),
    };
    let balance = host::wallet_balance(&wallet).balance_msat;
    let mut changes = [0i128; DAYS];
    let mut cursor = None;
    // Leave room in the host's 20 wallet-call budget for selection and balance checks.
    for _ in 0..16 {
        let page = host::list_payments(&host::ListPaymentsRequest {
            wallet_id: wallet_id.to_owned(),
            limit: Some(100),
            cursor,
            from: Some(start as u32),
            to: None,
            direction: None,
            status: None,
            tag: None,
        });
        for p in page.items {
            let time = u64::from(p.timestamp);
            if time >= start && time <= now {
                let day = ((time - start) / DAY) as usize;
                changes[day] += delta(&p.status, p.amount_msat, p.fee_msat);
            }
        }
        cursor = page.next_cursor;
        if cursor.is_none() {
            if host::wallet_balance(&wallet).balance_msat != balance {
                return Err(Error(503, "Balance changed during refresh. Please retry."));
            }
            return Ok(History {
                updated: now,
                sats: closing_balances(balance, changes)?,
            });
        }
    }
    Err(Error(
        422,
        "More than 1,600 payments in 30 days. Choose a different wallet.",
    ))
}

pub fn schedule(id: &str) {
    scheduler::set_schedule(&scheduler::Settings {
        id: Some(format!("gertybox.{id}")),
        handler: "refresh-wallet".into(),
        cron_expression: "*/5 * * * *".into(),
        timezone: "UTC".into(),
        payload_json: json!({"id": id}).to_string(),
        enabled: true,
        scope: "user".into(),
    });
}

pub fn unschedule(id: &str) {
    scheduler::delete_schedule(&scheduler::DeleteRequest {
        id: format!("gertybox.{id}"),
        scope: "user".into(),
    });
}

// Match LNbits' daily closing balances, including fees on pending outgoing payments.
fn delta(status: &str, amount: i64, fee: u64) -> i128 {
    if amount < 0 && matches!(status, "success" | "pending") {
        i128::from(amount) - i128::from(fee)
    } else if status == "success" {
        i128::from(amount)
    } else {
        0
    }
}

fn closing_balances(balance: i64, changes: [i128; DAYS]) -> Outcome<[i64; DAYS]> {
    let mut current = i128::from(balance);
    let mut sats = [0; DAYS];
    for day in (0..DAYS).rev() {
        sats[day] = (current / 1000)
            .try_into()
            .map_err(|_| Error(422, "Balance out of range."))?;
        current -= changes[day];
    }
    Ok(sats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fee_inclusive_daily_closes_carry_over_idle_days() {
        let mut changes = [0; DAYS];
        changes[29] = delta("pending", -9500, 500) + delta("failed", -3000, 10);
        changes[27] = delta("success", 20_000, 10) + delta("pending", 1000, 0);
        changes[26] = delta("success", -4800, 200);
        let balances = closing_balances(25_000, changes).unwrap();
        assert_eq!(&balances[25..], &[20, 15, 35, 35, 25]);
        assert_eq!(balances[0], 20);
    }
}
