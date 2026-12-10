// Local WebSocket probe for smoke run A (spec 0015, S7).
//   node scripts/dev/ws-probe.mjs [ws://127.0.0.1:46821] [frames]
// Connects like a wuwa-maps tab, prints each frame as JSON with sorted keys,
// and exits non-zero if the first frame is not {"type":"local-offer"}.
// Needs Node 22+ (global WebSocket).

const url = process.argv[2] ?? 'ws://127.0.0.1:46821';
const limit = Number(process.argv[3] ?? 5);

const sortKeys = (v) =>
  Array.isArray(v)
    ? v.map(sortKeys)
    : v && typeof v === 'object'
      ? Object.fromEntries(
          Object.keys(v)
            .sort()
            .map((k) => [k, sortKeys(v[k])]),
        )
      : v;

let count = 0;
const ws = new WebSocket(url);
const timer = setTimeout(() => {
  console.error(`no frame within 5 s from ${url}`);
  process.exit(2);
}, 5000);

ws.addEventListener('message', (e) => {
  let frame;
  try {
    frame = JSON.parse(e.data);
  } catch {
    console.error(`not JSON: ${e.data}`);
    process.exit(1);
  }
  console.log(JSON.stringify(sortKeys(frame)));
  if (count === 0 && frame.type !== 'local-offer') {
    console.error('first frame is not local-offer');
    process.exit(1);
  }
  count += 1;
  if (count >= limit) {
    clearTimeout(timer);
    ws.close();
  }
});
ws.addEventListener('close', () => process.exit(count > 0 ? 0 : 1));
ws.addEventListener('error', () => {
  console.error(`cannot connect to ${url}`);
  process.exit(2);
});
