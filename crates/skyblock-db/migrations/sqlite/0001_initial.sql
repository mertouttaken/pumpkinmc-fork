CREATE TABLE players (
    uuid BLOB PRIMARY KEY NOT NULL CHECK (length(uuid) = 16),
    username TEXT NOT NULL CHECK (length(username) > 0),
    balance INTEGER NOT NULL DEFAULT 0 CHECK (balance >= 0),
    created_at INTEGER NOT NULL,
    last_seen INTEGER NOT NULL CHECK (last_seen >= created_at)
) STRICT;

CREATE TABLE islands (
    id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    owner_uuid BLOB NOT NULL REFERENCES players (uuid) CHECK (length(owner_uuid) = 16),
    grid_x INTEGER NOT NULL CHECK (grid_x BETWEEN -2147483648 AND 2147483647),
    grid_z INTEGER NOT NULL CHECK (grid_z BETWEEN -2147483648 AND 2147483647),
    size_radius INTEGER NOT NULL CHECK (size_radius BETWEEN -2147483648 AND 2147483647 AND size_radius > 0),
    level INTEGER NOT NULL CHECK (level >= 0),
    gen_tier INTEGER NOT NULL CHECK (gen_tier BETWEEN -2147483648 AND 2147483647 AND gen_tier >= 0),
    spawn_x REAL NOT NULL CHECK (spawn_x BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    spawn_y REAL NOT NULL CHECK (spawn_y BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    spawn_z REAL NOT NULL CHECK (spawn_z BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    locked INTEGER NOT NULL CHECK (locked IN (0, 1)),
    UNIQUE (grid_x, grid_z),
    -- Check the owner and membership together when the creating transaction commits.
    CONSTRAINT islands_owner_membership_fk FOREIGN KEY (id, owner_uuid)
        REFERENCES island_members (island_id, owner_member_uuid) DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX islands_owner_idx ON islands (owner_uuid);

CREATE TABLE island_members (
    island_id BLOB NOT NULL REFERENCES islands (id) ON DELETE CASCADE CHECK (length(island_id) = 16),
    player_uuid BLOB NOT NULL REFERENCES players (uuid) CHECK (length(player_uuid) = 16),
    role TEXT NOT NULL CHECK (role IN ('OWNER', 'CO_OWNER', 'MEMBER', 'COOP')),
    owner_member_uuid BLOB GENERATED ALWAYS AS (CASE WHEN role = 'OWNER' THEN player_uuid END) STORED,
    PRIMARY KEY (island_id, player_uuid),
    UNIQUE (island_id, owner_member_uuid)
) STRICT;

CREATE INDEX island_members_player_idx ON island_members (player_uuid);
CREATE UNIQUE INDEX island_members_owner_idx ON island_members (island_id) WHERE role = 'OWNER';

CREATE TABLE auctions (
    id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    seller_uuid BLOB NOT NULL REFERENCES players (uuid) CHECK (length(seller_uuid) = 16),
    item_nbt BLOB NOT NULL,
    price INTEGER NOT NULL CHECK (price > 0),
    expires_at INTEGER NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('ACTIVE', 'SOLD', 'EXPIRED', 'CANCELLED'))
) STRICT;

CREATE INDEX auctions_seller_idx ON auctions (seller_uuid);
CREATE INDEX auctions_expiration_idx ON auctions (status, expires_at);

CREATE TABLE audit_transactions (
    id BLOB PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    from_uuid BLOB REFERENCES players (uuid) CHECK (length(from_uuid) = 16),
    to_uuid BLOB REFERENCES players (uuid) CHECK (length(to_uuid) = 16),
    amount INTEGER NOT NULL CHECK (amount > 0),
    reason TEXT NOT NULL CHECK (length(reason) > 0),
    created_at INTEGER NOT NULL,
    CHECK (from_uuid IS NOT NULL OR to_uuid IS NOT NULL)
) STRICT;

CREATE INDEX audit_transactions_from_idx ON audit_transactions (from_uuid, created_at);
CREATE INDEX audit_transactions_to_idx ON audit_transactions (to_uuid, created_at);
