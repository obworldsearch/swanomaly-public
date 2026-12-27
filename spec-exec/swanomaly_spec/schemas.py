"""Appendix B schemas as data (field order is normative)."""

from .borsh import BOOL, BYTES, I32, I64, STR, U8, U16, U32, U64, U128, Fixed, Opt, Vec, enum, struct

HASH = Fixed(32)
ADDRESS = Fixed(21)

_TEMPLATE_FIELDS = (
    ("version", U32),
    ("chain_id", U32),
    ("height", U64),
    ("prev_hash", HASH),
    ("timestamp", U64),
    ("table_id", U32),
    ("table_version", U32),
    ("difficulty_bits", I64),
    ("rarity_bits", I64),
    ("flags", U32),
    ("tx_root", HASH),
    ("share_root", HASH),
    ("state_root", HASH),
    ("miner", ADDRESS),
)
TEMPLATE = struct(*_TEMPLATE_FIELDS)
# ADR 0139: the trace digest and the nonce of the winning attempt are in the clear (265 bytes).
BLOCK_HEADER = struct(*_TEMPLATE_FIELDS, ("trace_digest", HASH), ("nonce", Fixed(32)))

# A paid share is self-contained: any node replays the attempt from the template and the nonce (ADR 0139).
SHARE_LEAF = struct(("template", TEMPLATE), ("nonce", Fixed(32)), ("trace_digest", HASH), ("ticket", HASH))

# ADR 0134: keys and signatures carry a scheme tag (enum order is the Borsh tag).
AUTH_KEY = enum(
    ("Ed25519", Fixed(32)),
    ("Hybrid", struct(("ed25519", Fixed(32)), ("ml_dsa_65", Fixed(1952)))),
)
AUTH_SIG = enum(
    ("Ed25519", Fixed(64)),
    ("Hybrid", struct(("ed25519", Fixed(64)), ("ml_dsa_65", Fixed(3309)))),
)
MULTISIG_POLICY = struct(("threshold", U8), ("keys", Vec(AUTH_KEY)), ("required", BYTES))
TABLE_ENTRY = struct(
    ("table_id", U32),
    ("version", U32),
    ("code", Fixed(6)),
    ("public_name", STR),
    ("family", Fixed(3)),
    ("sigil", U16),
    ("cost_class", U8),
    ("base_weight", U32),
    ("alpha_q16", U32),
    ("cal_min", I64),
    ("cal_max", I64),
    ("work_offset", I64),
    ("manifest_hash", HASH),
    ("package_hash", HASH),
    ("calibration_commitment", HASH),
    ("activation_height", U64),
)
REGISTRY_ACTION = enum(
    ("Add", TABLE_ENTRY),
    ("Upgrade", TABLE_ENTRY),
    ("Reweight", struct(("table_id", U32), ("base_weight", U32), ("activation_height", U64))),
    ("Deprecate", struct(("table_id", U32), ("emergency", BOOL))),
    ("Retire", struct(("table_id", U32))),
)
TX_KIND = enum(
    ("Transfer", struct(("to", ADDRESS), ("amount", U64), ("memo", BYTES))),
    ("MultisigCreate", struct(("policy", MULTISIG_POLICY))),
    ("MultisigUpdate", struct(("policy", MULTISIG_POLICY))),
    ("SponsorTable", struct(("table_id", U32), ("amount", U64), ("duration_blocks", U32))),
    ("RegistryUpdate", struct(("action", REGISTRY_ACTION))),
    ("MultisigRotate", struct(("policy", MULTISIG_POLICY), ("proofs", Vec(AUTH_SIG)))),
)
# ADR 0176: what a new key signs when a founder policy is replaced.
KEY_ROTATION = struct(("chain_id", U32), ("sender", ADDRESS), ("nonce", U64), ("policy", MULTISIG_POLICY))
TRANSACTION = struct(("chain_id", U32), ("sender", ADDRESS), ("nonce", U64), ("fee", U64), ("kind", TX_KIND))
KEY_SIGNATURE = struct(("key_index", U8), ("key", AUTH_KEY), ("signature", AUTH_SIG))
SIGNED_TRANSACTION = struct(("tx", TRANSACTION), ("signatures", Vec(KEY_SIGNATURE)))

BLOCK_BODY = struct(("transactions", Vec(SIGNED_TRANSACTION)), ("share_payouts", Vec(SHARE_LEAF)))
BLOCK = struct(("header", BLOCK_HEADER), ("body", BLOCK_BODY))

# B.6 state entries, plus ChainTotals and ScheduledChange (ADR 0013).
VESTING = struct(("allocation", U64), ("start_height", U64), ("locked_bps_at_start", U16), ("duration_blocks", U64))
ACCOUNT = struct(("balance", U64), ("nonce", U64), ("multisig", Opt(MULTISIG_POLICY)), ("vesting", Opt(VESTING)))
TABLE_STATE = struct(("entry", TABLE_ENTRY), ("status", U8), ("c_t", I64), ("u_t", I64), ("sponsored_weight", U64))
SPONSORSHIP = struct(
    ("id", HASH),
    ("table_id", U32),
    ("weight", U64),
    ("start_height", U64),
    ("end_height", U64),
    ("pool_remaining", U64),
)
DIFFICULTY_ANCHOR = struct(("height", U64), ("l", I64), ("parent_timestamp", U64))
CHAIN_TOTALS = struct(("height", U64), ("mined_supply", U64), ("round_pool", U64))
SCHEDULED_CHANGE = enum(("Registry", REGISTRY_ACTION), ("SponsorshipEnd", struct(("id", HASH))))
SCHEDULE = Vec(SCHEDULED_CHANGE)
# ADR 0087.
MATURING_CREDIT = struct(("height", U64), ("amount", U64))
MATURING = struct(("credits", Vec(MATURING_CREDIT)))
FOUNDER_VESTING = struct(("window_amount", U64), ("weight", U128), ("sponsored", U64))
TESTNET_PARTICIPANT = struct(("payout", U64), ("periods", U16), ("bonus", U64))
TOKENOMICS = struct(
    ("slow_start_blocks", U64),
    ("slow_start_initial_bps", U16),
    ("founder_operations_bps", U16),
    ("founder_vesting_blocks", U64),
    ("testnet_ceiling", U64),
    ("testnet_conversion_cap", U64),
    ("testnet_tswnm_per_swnm", U64),
    ("dev_fund_bps", U16),
    ("launch_dev_fund_bps", U16),
    ("launch_fund_blocks", U64),
)

# State kind bytes (ADR 0006 row 7, ADR 0013).
KIND_ACCOUNT = 0
KIND_TABLE = 1
KIND_SPONSORSHIP = 2
KIND_DIFFICULTY_ANCHOR = 5
KIND_CHAIN_TOTALS = 6
KIND_SCHEDULE = 7
KIND_MATURING = 8
# Kind 9 was a removed kind (ADR 0049, removed by ADR 0143): reserved, do not reuse.
KIND_FOUNDER_VESTING = 10
KIND_TESTNET_PARTICIPANT = 11
KIND_TOKENOMICS = 12

# ADR 0142: the AI model of a table, its held-out window, and the training switch.
MODEL_PARAMS = struct(("k", U16), ("h", U16), ("lr_q16", I64), ("clip", I64), ("baseline_q16", I64))
MODEL_RECORD = struct(
    ("task_version", U32),
    ("version", U64),
    ("dim", U16),
    ("hidden", U16),
    ("params", MODEL_PARAMS),
    ("weights", Vec(I32)),
)
FROZEN_SCORE = struct(
    ("window", U64),
    ("first_version", U64),
    ("model_version", U64),
    ("score_num", U128),
    ("baseline_num", U128),
    ("n", U64),
)
HELDOUT_RECORD = struct(
    ("window", U64),
    ("first_version", U64),
    ("score_num", U128),
    ("baseline_num", U128),
    ("n", U64),
    ("frozen", Opt(FROZEN_SCORE)),
)
TRAINING_PARAMS = struct(("start_height", U64))
KIND_MODEL = 13
KIND_HELDOUT = 14
KIND_TRAINING_PARAMS = 15
# ADR 0149 part C: the hash of the dataset file a real-data model trains on, written at genesis only.
DATASET_RECORD = struct(("hash", HASH))
KIND_DATASET = 16
# ADR 0164: the founder's payout address, written at genesis only when the genesis file carries one.
FOUNDER_PAYOUT_RECORD = struct(("address", ADDRESS))
KIND_FOUNDER_PAYOUT = 17
