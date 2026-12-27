// The two lists of the closed public testnet's program, byte for byte (CSV text). `LEDGER_CSV` is the list the program pays from;
// `FIRST_LEDGER_CSV` is the list first frozen, kept unchanged. test/testnet-ledger.test.ts checks both against their SHA-256 and
// Merkle roots and checks that no address has less in the first than in the second.
export const LEDGER_CSV = `address,tswnm_cygnets,blocks_won,share_payouts,first_height,last_height,payout_cygnets
tswnm1q8424vsyqc4y989l0l6yndcj2mmlnkk8z5hl3a6u,2896774048,5,67,6019,6138,144838702
tswnm1q8cex758dz3h8pn3xas2lvu36jt70ygrv5y9l6ec,23249569219,34,57,856,915,1162478460
tswnm1q8hk9gd0dz37jy400n9xhmsxymfsnd69dsny03a2,683424156,2,7,3209,3219,34171207
tswnm1q8jvkyaxdk896l9kuky9lnp80t5matvy5szqqn7l,17561310366,24,697,1067,5853,878065518
tswnm1q8l994jvjzlrp4tt7gyaysuchzy5hq4qw5kup4yq,4660700231,9,199,5570,6138,233035011
tswnm1q8nh62wqqng7fvc09zncke5pkarl0m6vqu4c243k,33524697024,50,625,5292,6138,1676234851
tswnm1q8snm0qsnt2g5pgyat70hd45fcupka75ru4tm4gz,15512564,0,2,3278,3282,775628
tswnm1q8tav0thp4xwkd2hm3z6wgk7wqus6ssvys6m590d,29883109026,28,504,4714,6137,1494155451
tswnm1q8tuml7mvt5eqy0xd8vtlkrzatpte24m8gyetj6j,99460265,0,15,5978,6138,4973013
tswnm1q8v5hpr358ptca8hx8zhz90v0dsymaq3gqrlshzd,141954797707,210,2590,2620,6138,7097739885
tswnm1q8yku75mutkk0k0uucwcmvd35299h74wf56prx72,55766907144,87,1576,3008,6138,2788345357
tswnm1q92kh8k7g8gjxhh7rjxw46f36ey750658ue9790m,8080192,0,1,6122,6122,404009
tswnm1q93u4k54k2q4xpyd9kklwy3xx30ear5qqqajtwum,26850459397,36,415,5624,6138,1342522969
tswnm1q9a6a0wr0v9qx7c00g7pkwnmspmw52xq2vk0flga,54046573095,75,1464,1067,6135,2702328654
tswnm1q9djsma228luuahgswvxdsmzxfsu7tlqev2a3ygc,44092640,0,6,4589,4622,2204632
tswnm1q9gxdnz7n34h2jvgkfcfcfuz4pxd99m4asjsjmps,226721344925,333,1395,3996,6138,11336067246
tswnm1q9nz5qd84pfgsl9vda0kvpf55uxmwrqfxc69l6g0,70613387945,104,1430,4057,6138,3530669397
tswnm1q9xlwc4s95cf7ayndlgaa70g3v78cgycac0dk3w6,337987778354,431,3909,972,6138,16899388917
tswnm1qrm077j9psv0favg7qupvcp80m9p0cg7nqz6y84l,11946711,0,2,5106,5107,597335
tswnm1qx0pgcazajtq0t0nt5mqys3rxu8nzcf9s5fvkh6e,26296464,0,3,3298,3314,1314823
tswnm1qxc0dw04du2rxyx5ajdkfgmjcdt5g5l6vyz7uh4d,3991524084,5,89,3664,4021,199576204
tswnm1qxhe8l84altpt4j84fs4z9wk2dp0e6u4ly6st8nl,18038656405,21,722,2443,6137,901932820
tswnm1qxl0654gpg4pxd8tlz9kzvlxffxtndz4kyhjn2n5,675010412,1,1,1,2,33750520
tswnm1qxnenlk475sy8rkv2kp23sm6luvzmcks7u6ulchv,25699677353,34,315,3171,3603,1284983867
tswnm1qxq309jylj9um7j933pg5s6xr960ufq0sy5mcelx,452568714436,669,3737,1318,6138,22628435721
tswnm1qxqwalqvm848lumwff8za4dr4enpk69q758ztyh6,59676469089,79,1100,3256,6117,2983823454
tswnm1qxwp2tcgdhn9mk8w79twa4pvy5aatptsxv8sp3uf,131053775679,196,229,2,1314,6552688783
tswnm1qy2tutpjs6tjpw3s4qlfk2tqr4v7ej9z3cd59hl6,285020386,1,3,4033,4035,14251019
tswnm1qy53jy999n42jpxaw7s90wdksyye00uxvvp8yr5p,39110286,0,4,3212,3222,1955514
tswnm1qy6gz820hr7ryxah0m3k0v033qdg5a6y6u6unwwq,420593693248,607,1026,111,4214,21029684662
tswnm1qy9u4dy42ay8e3ctrzg8qladqywz8gz7459gkjfr,812927941042,1193,4142,1154,5924,40646397052
tswnm1qychqf5755xwu7dlr9g4fkca3dxm9kgz954uy2gq,6198270752,9,373,3231,6012,309913537
tswnm1qyh5w4v7q9f2a3wetq5hnwgzpk6mgygenvxsmujh,29901704,0,2,4584,4585,1495085
tswnm1qykumqqt6d5eu54uunnde3santfps802pq8lg76l,345223020552,504,2761,1016,6138,17261151027
tswnm1qyletmkpy4ruk8satqk0mzq4lnt2ntkyzu60j697,986302144720,1326,3195,686,6138,49315107236
tswnm1qyn3jhtsgvmgunvw9lz32ex029p8wwv28qkqfeug,7081549378,14,242,3740,6137,354077468
tswnm1qynvfaa5t4u2m00egym4cg3rnka5a4u4d5a8ulfj,22415601,0,2,5404,5920,1120780
tswnm1qyrcgn6qk80s8nrquthcjr3y9dkm9eaufqygsqrn,9190486050,15,19,342,362,459524302
tswnm1qysehrc52ee9syns0hg9r7vz8edjjcmmz52p5p5r,59953893,0,7,4946,4956,2997694
tswnm1qyummmkjxpy07h0pnvu89kx02uwpgp65zg77rhnp,1867461193,1,10,4805,4826,93373059
tswnm1qyzyyvx9lp6l9j8uaz6gpg3sgd9ym4asrctslw68,30758094008,35,486,4886,6125,1537904700
`;

export const FIRST_LEDGER_CSV = `address,tswnm_cygnets,blocks_won,share_payouts,first_height,last_height,payout_cygnets
tswnm1q8424vsyqc4y989l0l6yndcj2mmlnkk8z5hl3a6u,2896773930,5,67,6019,6138,144838696
tswnm1q8cex758dz3h8pn3xas2lvu36jt70ygrv5y9l6ec,22959130994,34,57,856,915,1147956549
tswnm1q8hk9gd0dz37jy400n9xhmsxymfsnd69dsny03a2,683424144,2,7,3209,3219,34171207
tswnm1q8jvkyaxdk896l9kuky9lnp80t5matvy5szqqn7l,17147862595,24,697,1067,5853,857393129
tswnm1q8l994jvjzlrp4tt7gyaysuchzy5hq4qw5kup4yq,4603878194,9,199,5570,6138,230193909
tswnm1q8nh62wqqng7fvc09zncke5pkarl0m6vqu4c243k,33307007630,50,625,5292,6138,1665350381
tswnm1q8snm0qsnt2g5pgyat70hd45fcupka75ru4tm4gz,15512564,0,2,3278,3282,775628
tswnm1q8tav0thp4xwkd2hm3z6wgk7wqus6ssvys6m590d,29867076906,28,504,4714,6137,1493353845
tswnm1q8tuml7mvt5eqy0xd8vtlkrzatpte24m8gyetj6j,99460254,0,15,5978,6138,4973012
tswnm1q8v5hpr358ptca8hx8zhz90v0dsymaq3gqrlshzd,141320955035,210,2590,2620,6138,7066047751
tswnm1q8yku75mutkk0k0uucwcmvd35299h74wf56prx72,55279124753,87,1576,3008,6138,2763956237
tswnm1q92kh8k7g8gjxhh7rjxw46f36ey750658ue9790m,8080192,0,1,6122,6122,404009
tswnm1q93u4k54k2q4xpyd9kklwy3xx30ear5qqqajtwum,26676507276,36,415,5624,6138,1333825363
tswnm1q9a6a0wr0v9qx7c00g7pkwnmspmw52xq2vk0flga,52106353282,75,1464,1067,6135,2605317664
tswnm1q9djsma228luuahgswvxdsmzxfsu7tlqev2a3ygc,40138045,0,6,4589,4622,2006902
tswnm1q9gxdnz7n34h2jvgkfcfcfuz4pxd99m4asjsjmps,225527483625,333,1395,3996,6138,11276374181
tswnm1q9nz5qd84pfgsl9vda0kvpf55uxmwrqfxc69l6g0,70117714267,104,1430,4057,6138,3505885713
tswnm1q9xlwc4s95cf7ayndlgaa70g3v78cgycac0dk3w6,330481153990,431,3909,972,6138,16524057699
tswnm1qrm077j9psv0favg7qupvcp80m9p0cg7nqz6y84l,11946711,0,2,5106,5107,597335
tswnm1qx0pgcazajtq0t0nt5mqys3rxu8nzcf9s5fvkh6e,26296464,0,3,3298,3314,1314823
tswnm1qxc0dw04du2rxyx5ajdkfgmjcdt5g5l6vyz7uh4d,3949733597,5,89,3664,4021,197486679
tswnm1qxhe8l84altpt4j84fs4z9wk2dp0e6u4ly6st8nl,17701711500,21,722,2443,6137,885085575
tswnm1qxl0654gpg4pxd8tlz9kzvlxffxtndz4kyhjn2n5,675010412,1,1,1,2,33750520
tswnm1qxnenlk475sy8rkv2kp23sm6luvzmcks7u6ulchv,25478929415,34,315,3171,3603,1273946470
tswnm1qxq309jylj9um7j933pg5s6xr960ufq0sy5mcelx,445230851527,669,3737,1318,6138,22261542576
tswnm1qxqwalqvm848lumwff8za4dr4enpk69q758ztyh6,59161035162,79,1100,3256,6117,2958051758
tswnm1qxwp2tcgdhn9mk8w79twa4pvy5aatptsxv8sp3uf,127459277103,196,229,2,1314,6372963855
tswnm1qy2tutpjs6tjpw3s4qlfk2tqr4v7ej9z3cd59hl6,285020382,1,3,4033,4035,14251019
tswnm1qy53jy999n42jpxaw7s90wdksyye00uxvvp8yr5p,39110286,0,4,3212,3222,1955514
tswnm1qy6gz820hr7ryxah0m3k0v033qdg5a6y6u6unwwq,413337714907,607,1026,111,4214,20666885745
tswnm1qy9u4dy42ay8e3ctrzg8qladqywz8gz7459gkjfr,798057467830,1193,4142,1154,5924,39902873391
tswnm1qychqf5755xwu7dlr9g4fkca3dxm9kgz954uy2gq,6182969834,9,373,3231,6012,309148491
tswnm1qyh5w4v7q9f2a3wetq5hnwgzpk6mgygenvxsmujh,29901703,0,2,4584,4585,1495085
tswnm1qykumqqt6d5eu54uunnde3santfps802pq8lg76l,339447008951,504,2761,1016,6138,16972350447
tswnm1qyletmkpy4ruk8satqk0mzq4lnt2ntkyzu60j697,978374723695,1326,3195,686,6138,48918736184
tswnm1qyn3jhtsgvmgunvw9lz32ex029p8wwv28qkqfeug,7026616467,14,242,3740,6137,351330823
tswnm1qynvfaa5t4u2m00egym4cg3rnka5a4u4d5a8ulfj,22415600,0,2,5404,5920,1120780
tswnm1qyrcgn6qk80s8nrquthcjr3y9dkm9eaufqygsqrn,9190485815,15,19,342,362,459524290
tswnm1qysehrc52ee9syns0hg9r7vz8edjjcmmz52p5p5r,59953881,0,7,4946,4956,2997694
tswnm1qyummmkjxpy07h0pnvu89kx02uwpgp65zg77rhnp,1867461086,1,10,4805,4826,93373054
tswnm1qyzyyvx9lp6l9j8uaz6gpg3sgd9ym4asrctslw68,30721257077,35,486,4886,6125,1536062853
`;

/** Addresses of the founder, the team and the project: on both lists, never paid. */
export const EXCLUDED_TESTNET_ADDRESSES: readonly string[] = [
  "tswnm1qxl0654gpg4pxd8tlz9kzvlxffxtndz4kyhjn2n5",
  "tswnm1qxwp2tcgdhn9mk8w79twa4pvy5aatptsxv8sp3uf",
  "tswnm1qyh5w4v7q9f2a3wetq5hnwgzpk6mgygenvxsmujh",
];

export interface LedgerLine {
  address: string;
  /** Testnet cygnets of the list first frozen. */
  firstCygnets: bigint;
  /** Testnet cygnets of the list the program pays from. */
  cygnets: bigint;
  /** Mainnet cygnets the program pays for this line when the address is linked; zero when the address is excluded. */
  payout: bigint;
  excluded: boolean;
}

const rows = (csv: string): string[][] => csv.trimEnd().split("\n").slice(1).map((line) => line.split(","));

/** Both lists joined, one line per address, in the order of the files (by address). */
export function ledgerLines(): LedgerLine[] {
  const first = new Map(rows(FIRST_LEDGER_CSV).map((r) => [r[0]!, BigInt(r[1]!)]));
  return rows(LEDGER_CSV).map((r) => {
    const excluded = EXCLUDED_TESTNET_ADDRESSES.includes(r[0]!);
    return { address: r[0]!, firstCygnets: first.get(r[0]!) ?? 0n, cygnets: BigInt(r[1]!), payout: excluded ? 0n : BigInt(r[6]!), excluded };
  });
}

/** 8 decimals, thousands separated, from whole cygnets: no floating point. */
export function coins(cygnets: bigint): string {
  const whole = (cygnets / 100_000_000n).toLocaleString("en-US");
  return `${whole}.${(cygnets % 100_000_000n).toString().padStart(8, "0")}`;
}
