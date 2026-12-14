-- SPDX-License-Identifier: AGPL-3.0-only
-- Dark Blood Online relational SQLite schema.

CREATE TABLE IF NOT EXISTS accounts (
    uid INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,
    cash INTEGER NOT NULL DEFAULT 0,
    depot_ar INTEGER NOT NULL DEFAULT 0,
    depot_slots INTEGER NOT NULL DEFAULT 30,
    monster_card_max_slots INTEGER NOT NULL DEFAULT 60,
    cash_items_json TEXT NOT NULL DEFAULT '[]',
    monster_card_album_json TEXT NOT NULL DEFAULT '[]'
);

CREATE TABLE IF NOT EXISTS account_depot_items (
    account_uid INTEGER NOT NULL REFERENCES accounts(uid) ON DELETE CASCADE,
    uid INTEGER NOT NULL,
    code TEXT NOT NULL,
    container INTEGER NOT NULL,
    slot INTEGER NOT NULL,
    count INTEGER NOT NULL DEFAULT 1,
    durability REAL,
    upgrade INTEGER NOT NULL DEFAULT 65535,
    quality INTEGER NOT NULL DEFAULT 0,
    extra_json TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY (account_uid, uid)
);

CREATE TABLE IF NOT EXISTS account_monster_cards (
    account_uid INTEGER NOT NULL REFERENCES accounts(uid) ON DELETE CASCADE,
    uid INTEGER NOT NULL,
    code TEXT NOT NULL,
    level INTEGER NOT NULL DEFAULT 0,
    owner_uid INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_uid, uid)
);

CREATE TABLE IF NOT EXISTS characters (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account TEXT NOT NULL REFERENCES accounts(name) ON DELETE CASCADE,
    name TEXT UNIQUE NOT NULL,
    char_class INTEGER NOT NULL,
    level INTEGER NOT NULL,
    exp INTEGER NOT NULL DEFAULT 0,
    gold INTEGER NOT NULL DEFAULT 0,
    gp INTEGER NOT NULL DEFAULT 0,
    sp INTEGER NOT NULL DEFAULT 0,
    total_ap INTEGER NOT NULL DEFAULT 0,
    guild_id INTEGER,
    delete_time INTEGER,
    next_item_uid INTEGER NOT NULL DEFAULT 1,
    state_json TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS idx_characters_account ON characters(account);
CREATE INDEX IF NOT EXISTS idx_characters_guild ON characters(guild_id);

CREATE TABLE IF NOT EXISTS character_items (
    character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    uid INTEGER NOT NULL,
    code TEXT NOT NULL,
    container INTEGER NOT NULL,
    slot INTEGER NOT NULL,
    count INTEGER NOT NULL DEFAULT 1,
    durability REAL,
    upgrade INTEGER NOT NULL DEFAULT 65535,
    quality INTEGER NOT NULL DEFAULT 0,
    extra_json TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY (character_id, uid)
);
CREATE INDEX IF NOT EXISTS idx_character_items_slot ON character_items(character_id, container, slot);

CREATE TABLE IF NOT EXISTS character_skills (
    character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    skill_id INTEGER NOT NULL,
    level INTEGER NOT NULL,
    PRIMARY KEY (character_id, skill_id)
);

CREATE TABLE IF NOT EXISTS character_active_quests (
    character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    quest_id INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    tracked INTEGER NOT NULL DEFAULT 0,
    counters_json TEXT NOT NULL DEFAULT '[]',
    start_time INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (character_id, quest_id)
);

CREATE TABLE IF NOT EXISTS character_completed_quests (
    character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    quest_id INTEGER NOT NULL,
    ord INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (character_id, quest_id)
);

CREATE TABLE IF NOT EXISTS character_pets (
    character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    uid INTEGER NOT NULL,
    pet_code TEXT NOT NULL,
    name TEXT NOT NULL,
    level INTEGER NOT NULL DEFAULT 1,
    exp INTEGER NOT NULL DEFAULT 0,
    satiety INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 0,
    slot INTEGER NOT NULL DEFAULT -1,
    skills_json TEXT NOT NULL DEFAULT '[]',
    is_cash_food INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (character_id, uid)
);

CREATE TABLE IF NOT EXISTS character_contacts (
    character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('friend', 'block')),
    target_uid INTEGER NOT NULL,
    name TEXT NOT NULL,
    memo TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (character_id, kind, target_uid)
);

CREATE TABLE IF NOT EXISTS guilds (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,
    master_id INTEGER NOT NULL,
    siege_officer INTEGER,
    level INTEGER NOT NULL DEFAULT 1,
    money INTEGER NOT NULL DEFAULT 0,
    notice TEXT NOT NULL DEFAULT '',
    notice_time INTEGER NOT NULL DEFAULT 0,
    created INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS guild_members (
    guild_id INTEGER NOT NULL REFERENCES guilds(id) ON DELETE CASCADE,
    character_id INTEGER NOT NULL,
    grade INTEGER NOT NULL DEFAULT 0,
    join_time INTEGER NOT NULL DEFAULT 0,
    siege_team INTEGER,
    PRIMARY KEY (guild_id, character_id)
);

CREATE TABLE IF NOT EXISTS guild_history (
    guild_id INTEGER NOT NULL REFERENCES guilds(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    history_uid INTEGER NOT NULL,
    history_type INTEGER NOT NULL,
    actor_uid INTEGER NOT NULL,
    target_uid INTEGER NOT NULL,
    actor_name TEXT NOT NULL DEFAULT '',
    timestamp INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (guild_id, seq)
);

CREATE TABLE IF NOT EXISTS castles (
    code TEXT PRIMARY KEY,
    owner INTEGER REFERENCES guilds(id) ON DELETE SET NULL,
    challenger INTEGER REFERENCES guilds(id) ON DELETE SET NULL,
    breached INTEGER NOT NULL DEFAULT 0,
    captures INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS broker_listings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    seller_id INTEGER NOT NULL,
    seller_name TEXT NOT NULL,
    price INTEGER NOT NULL,
    created_at INTEGER NOT NULL DEFAULT 0,
    period_hours INTEGER NOT NULL DEFAULT 24,
    item_uid INTEGER NOT NULL,
    item_code TEXT NOT NULL,
    item_container INTEGER NOT NULL DEFAULT 0,
    item_slot INTEGER NOT NULL DEFAULT 0,
    item_count INTEGER NOT NULL DEFAULT 1,
    item_durability REAL,
    item_upgrade INTEGER NOT NULL DEFAULT 65535,
    item_quality INTEGER NOT NULL DEFAULT 0,
    item_extra_json TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS idx_broker_seller ON broker_listings(seller_id);

CREATE TABLE IF NOT EXISTS mailbox (
    uid INTEGER PRIMARY KEY AUTOINCREMENT,
    recipient_char_id INTEGER NOT NULL,
    sender_char_id INTEGER NOT NULL,
    sender_name TEXT NOT NULL,
    post_type INTEGER NOT NULL DEFAULT 0,
    title TEXT NOT NULL,
    content TEXT NOT NULL DEFAULT '',
    gold INTEGER NOT NULL DEFAULT 0,
    extra INTEGER NOT NULL DEFAULT 0,
    is_read INTEGER NOT NULL DEFAULT 0,
    has_item INTEGER NOT NULL DEFAULT 0,
    can_return INTEGER NOT NULL DEFAULT 1,
    remain_days INTEGER NOT NULL DEFAULT 30,
    send_time INTEGER NOT NULL,
    items_json TEXT NOT NULL DEFAULT '[]',
    is_deleted INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_mailbox_recipient ON mailbox(recipient_char_id);
CREATE INDEX IF NOT EXISTS idx_mailbox_sender ON mailbox(sender_char_id);
