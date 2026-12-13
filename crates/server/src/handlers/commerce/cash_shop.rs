// SPDX-License-Identifier: AGPL-3.0-only
//! Cash shop: balance (`2369`), Steam purchases into the account Premium inventory (`2712`/`2713`),
//! using Premium items (`2392`/`2394`), play options, contracts and notices.

use darkblood_protocol::messages::commerce::{
    BillingGetItemListAck, BillingGetItemListReq, BillingUseItemAck, BillingUseItemReq,
    CurrentCashAck, SteamBuyPackageAck, SteamBuyPackageReq, SteamFinalizeBuyItemAck,
    SteamInitBuyItemNot,
};
use darkblood_protocol::messages::social::{ContractUpdateAck, ContractUpdateReq};
use darkblood_protocol::messages::system::{
    HttpNoticeCheckAck, HttpNoticeCheckReq, PlayOptionUpdateReq,
};
use darkblood_protocol::results;
use darkblood_protocol::types::UPDATE_OWNER;

use crate::game::inventory::{add_reward_items, free_bag_slots, slots_needed};
use crate::state::ServerState;
use crate::transport::GameSession;

pub const OPCODE_CURRENT_CASH_REQ: u32 = 2369;
pub const OPCODE_STEAM_FINALIZE_BUY_REQ: u32 = 2713;
/// Unknown cash product (client string table).
const UNKNOWN_PRODUCT: u32 = 442;
/// Play options are a fixed 24-byte block.
const PLAY_OPTION_BYTES: usize = 24;

fn account_name(sess: &GameSession) -> &str {
    sess.account.as_deref().unwrap_or("OfflinePlayer")
}

fn cash_items(state: &ServerState, sess: &GameSession) -> Vec<u32> {
    state
        .db
        .ensure_account(account_name(sess))
        .map(|a| a.cash_items)
        .unwrap_or_default()
}

/// `2712 SteamInitBuyItemNot`: purchased products go to the account's Premium inventory
/// (shared by its characters); `2714` carries the whole list.
fn handle_steam_init_buy(state: &ServerState, sess: &GameSession, body: &[u8]) {
    let req = SteamInitBuyItemNot::from_bytes(body).unwrap_or_default();
    let ack = if sess.char_id.is_none() {
        SteamFinalizeBuyItemAck {
            result: results::NO_EXIST_CHAR as _,
            ..Default::default()
        }
    } else {
        let catalog = &state.game_data.economy.cash_shop;
        let known = !req.product_ids.is_empty()
            && req
                .product_ids
                .iter()
                .all(|p| catalog.contains_key(&(*p as i32)));
        let mut items = cash_items(state, sess);
        if known && let Ok(mut acc) = state.db.ensure_account(account_name(sess)) {
            acc.cash_items.extend_from_slice(&req.product_ids);
            let _ = state.db.save_account(&acc);
            items = acc.cash_items;
        }
        SteamFinalizeBuyItemAck {
            result: if known { 0 } else { UNKNOWN_PRODUCT },
            cash_items: items,
            fail_exist: false,
            authorized: known,
        }
    };
    sess.send(&ack);
}

/// `2394 BillingUseItemReq` -> `2395`: move one Premium product into the character's bags.
fn handle_billing_use_item(state: &ServerState, sess: &GameSession, corr: u64, body: &[u8]) {
    let product = BillingUseItemReq::from_bytes(body).map_or(0, |r| r.product_id);
    let refuse = |result: i32| BillingUseItemAck {
        result: result as _,
        ..Default::default()
    };
    let Some(mut ch) = sess
        .char_id
        .and_then(|c| state.db.get_character(c).ok().flatten())
    else {
        return sess.reply(&refuse(results::NO_EXIST_CHAR), corr);
    };
    let Ok(mut acc) = state.db.ensure_account(account_name(sess)) else {
        return sess.reply(&refuse(results::INVALID_STATE), corr);
    };
    let Some(pos) = acc.cash_items.iter().position(|&p| p == product) else {
        return sess.reply(&refuse(results::INVEN_ITEM_NOT_FOUND), corr);
    };
    let Some(def) = state.game_data.economy.cash_shop.get(&(product as i32)) else {
        return sess.reply(&refuse(UNKNOWN_PRODUCT as i32), corr);
    };
    let reward = vec![(def.item_code.clone(), u32::from(def.quantity.max(1)))];
    if free_bag_slots(&ch)
        .is_some_and(|free| slots_needed(&state.game_data, Some(&ch), &reward) > free)
    {
        return sess.reply(&refuse(results::INVEN_FULL), corr);
    }
    let stored = add_reward_items(&state.game_data, &mut ch, &reward);
    acc.cash_items.remove(pos);
    if state.db.save_characters_with_account(&acc, &ch).is_err() {
        return sess.reply(&refuse(results::INVALID_STATE), corr);
    }
    sess.reply(
        &BillingUseItemAck {
            result: 0,
            cash_items: acc.cash_items,
            items: stored
                .iter()
                .map(|&i| ch.items[i].to_wire(&state.game_data, UPDATE_OWNER))
                .collect(),
        },
        corr,
    );
}

pub fn route(
    state: &ServerState,
    sess: &mut GameSession,
    opcode: u32,
    corr: u64,
    body: &[u8],
) -> bool {
    match opcode {
        OPCODE_CURRENT_CASH_REQ => {
            let cash = state
                .db
                .ensure_account(account_name(sess))
                .map_or(0, |a| a.cash);
            sess.reply(
                &CurrentCashAck {
                    cash,
                    ..Default::default()
                },
                corr,
            );
        }
        SteamInitBuyItemNot::OPCODE => handle_steam_init_buy(state, sess, body),
        OPCODE_STEAM_FINALIZE_BUY_REQ => {
            // coverage: partial
            sess.reply(
                &SteamFinalizeBuyItemAck {
                    cash_items: cash_items(state, sess),
                    ..Default::default()
                },
                corr,
            )
        }
        BillingGetItemListReq::OPCODE => sess.reply(
            &BillingGetItemListAck {
                result: 0,
                cash_items: cash_items(state, sess),
            },
            corr,
        ),
        BillingUseItemReq::OPCODE => handle_billing_use_item(state, sess, corr, body),
        HttpNoticeCheckReq::OPCODE => sess.reply(
            &HttpNoticeCheckAck {
                result: 0,
                watch: false,
            },
            corr,
        ),
        PlayOptionUpdateReq::OPCODE => {
            if let (Some(c), Ok(req)) = (sess.char_id, PlayOptionUpdateReq::from_bytes(body))
                && req.raw.len() == PLAY_OPTION_BYTES
                && let Ok(Some(mut ch)) = state.db.get_character(c)
            {
                ch.play_options = req.raw;
                let _ = state.db.save_character(&ch);
            }
        }
        ContractUpdateReq::OPCODE => {
            let contract_id = ContractUpdateReq::from_bytes(body).map_or(0, |r| r.contract_id);
            sess.reply(
                &ContractUpdateAck {
                    result: 0,
                    contract_id,
                },
                corr,
            );
        }
        // Steam packages are not sold offline.
        SteamBuyPackageReq::OPCODE => sess.reply(
            &SteamBuyPackageAck {
                result: results::INVALID_STATE as _,
            },
            corr,
        ),
        _ => return false,
    }
    true
}
