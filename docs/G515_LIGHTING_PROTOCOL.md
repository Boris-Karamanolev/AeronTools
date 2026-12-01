# G515 lighting: how G HUB holds host-controlled RGB (feature 0x8071)

This is a static reverse-engineering note, written for interoperability. Its source is the arm64 slice of
`/Applications/lghub.app/Contents/MacOS/lghub_agent.app/Contents/MacOS/lghub_agent`, the build installed on 2026-11-30.

**Method:**
- The binary was disassembled with `llvm-objdump` and the symbols were read with `nm -C`.
- C++ vtables were decoded from `__DATA_CONST` chained-fixup pointers.
- The protobuf schemas were decoded from the serialized descriptors embedded in the binary.
- No HID device was opened.

Addresses are arm64 virtual addresses in that build.

**Evidence labels:**
- Claims with no label were **read directly from code**.
- Claims marked **inferred** are reasoning from that code, from the field observations in the brief, or from naming.
- Claims marked **not in binary** cannot be answered from G HUB's code. Firmware behaviour is not in G HUB.

Report notation: `11 <dev> <featIdx> <fn<<4|swid> <params…>`. On the G515, `dev`=01 and `featIdx`=09. Below, `p[i]` is the i-th parameter byte, the byte after the function/swid byte.

---

## 1. Function and event map of 0x8071, as G HUB encodes it

The devio layer is `devio::Feature8071RGBEffects`. Every request below is the full parameter list that G HUB builds, read from the function bodies.

| fn | devio method (address) | Request params G HUB sends | Reply bytes G HUB reads |
|---|---|---|---|
| 0 | `GetInfo` / `GetRgbClusterInfo` / `GetEffectInfo(cluster, idx)` (0x101502294 / 0x1015023dc / 0x101502540) | `GetEffectInfo`: `[cluster, idx, 00, 00]` | effect info: `p[2..3]` = effect ID (big-endian), `p[4..5]`, `p[6..7]` |
| 1 | `SetEffectByIndex(_Async)` (0x101502ec8 / 0x101503014) | `[cluster, effectIndex, <param bytes as supplied>]`; see §4 | none used |
| 2 | `SetMultiLedRgbClusterPattern(a,b)` (0x1015044c8) | `[a, b]` | |
| 3 | `GetNvConfig` / `SetNvConfig` (0x101503a94 / 0x101503c54) | get `[00, cap>>8, cap]`; set `[01, cap>>8, cap, b3..b9]` | `p[3..9]` |
| 4 | `GetLEDBinInfo` (0x101503dc0) | | |
| 5 | `GetSWControl` (0x101503f10) | `[00, 00, 00]` | `p[1]` = "SW Control Flags", `p[2]` = second value |
| 5 | `SetSWControl(a, b)` (0x101504008) | `[01, a, b]` | |
| 6 | `SynchronizeEffect(cluster, v)` (0x1015045a8) | `[cluster, 00, v>>8, v]` | |
| 7 | `GetRgbPowerModeConfig` (0x1015040f0) | `[00, 00, 00, 00, 00, 00]` | `p[1..2]` flags (BE), `p[3..4]` param0 (BE), `p[5..6]` param1 (BE) |
| 7 | `SetRgbPowerModeConfig(flags, params)` (0x101504208) | `[01, flags>>8, flags, p0>>8, p0, p1>>8, p1]` | |
| 8 | `GetRgbPowerMode` (0x101504314) | `[00]` | `p[1]` |
| 8 | `SetRgbPowerMode(mode)` (0x1015043f0) | `[01, mode]` | |
| 9 | `Shutdown` (0x101504694) | | |
| 10 | `GetRateRestrictions` (0x101504754) | | |

`SetSWControl` builds the 3-byte request around a hard-coded first byte of 1, then calls the base `send` (vtable slot 0x18) with function number 5:

```
101504028  mov  w0, #0x3            ; 3-byte payload
101504040  strb w8(=1), [x0]        ; p0 = 01  (set)
101504044  strb w20, [x0, #0x1]     ; p1 = arg1
101504048  strb w19, [x0, #0x2]     ; p2 = arg2
101504064  mov  w1, #0x5            ; function 5
```

`SetRgbPowerModeConfig` packs `params` as two u16 values in one 32-bit register: p0 in the low half and p1 in the high half. Both are written big-endian:

```
101504240  mov w9,#1 ; strb w9,[x0]          ; 01
101504248  lsr w9,w20,#8 ; strb [x0,#1]      ; flags hi
101504250  strb w20,[x0,#2]                  ; flags lo
101504254  lsr x9,x19,#8 ; strb [x0,#3]      ; p0 hi
10150425c  strb w19,[x0,#4]                  ; p0 lo
101504260  lsr x9,x19,#24 ; strb [x0,#5]     ; p1 hi
101504268  strb w8(=x19>>16),[x0,#6]         ; p1 lo
101504284  mov w1,#0x7                       ; function 7
```

In every getter/setter pair, the first byte 00 means get and 01 means set (fn3, fn5, fn7, fn8).

### Events (device to host, software ID 0)

`Feature8071RGBEffects::onFeatureReport` (0x1015048e4) dispatches on the event number through a jump table at 0x102b4f660 (bytes `00 33 11 22`). Each branch loads a pointer-to-member for a `Report` vtable slot and the name string used for the producer:

| event | handler (G HUB logic, address) | Name string at |
|---|---|---|
| 0 (`…09 00 …`) | `onSyncReport` (0x101af81b0) | 0x1030c821d |
| 1 (`…09 10 …`) | `onUserActivity` (0x101af82a8) | 0x1030c824a |
| 2 | `onRGBClusterChanged` (0x101af85f4) | 0x1030c8279 |
| 3 | `OnNvEffectSyncEvent` (0x101afa614) | 0x1030c82ad |

**Event 1 payload.**
- `p[0]` is the activity code. The log string at 0x1030d969e reads "Received user activity event with activity code %d".
- G HUB treats `p[0] == 0` as "user went inactive" and anything else as "user active again" (see §2).

**Event 0 payload.**
- `p[0]` is the cluster.
- `p[1..2]` is a big-endian u16, the device's current animation phase in ms. `0x0BA0` is 2976 ms.

  ```
  101af81dc  ldrb w20,[x8]          ; cluster
  101af8224  ldurh w8,[x8,#1]
  101af8228  rev16 w2,w8            ; phase (BE)
  101af823c  bl  _x8070_style_sync_drift_check
  101af8250  ldr x8,[x8,#0x98]      ; -> SynchronizeEffect(cluster, correction)
  ```

- The drift check (0x101fb34d0) compares the phase with `steady_clock::now() mod period`. It returns true only when the drift exceeds about 1 % of the period (constant `0x3c23d70a` = 0.01). Only then does G HUB send fn6 `SynchronizeEffect`.
- This keeps several devices' animations in lockstep. For a single keyboard it is safe to ignore event 0 (**inferred**: the event drives no state in G HUB other than that resync).

---

## 2. G HUB's state machine for 0x8071

`feature_8071_lighting_effects` is the logic class. `[this+0x5c0]` is the `IFeature8071RGBEffects` pointer. Its interface vtable has its address point at 0x103347280; the slots used below are +0x30 `SetEffectByIndex`, +0x38 `SetEffectByIndex_Async`, +0x40 `GetNvConfig`, +0x48 `SetNvConfig`, +0x50 `GetSWControl`, +0x58 `SetSWControl`, +0x70 `GetRgbPowerModeConfig`, +0x78 `SetRgbPowerModeConfig`, +0x80 `GetRgbPowerMode`, +0x88 `SetRgbPowerMode`, +0x90 `Shutdown` and +0x98 `SynchronizeEffect`.

**Fields of the logic object, as named by how they are used:**

| offset | meaning | source |
|---|---|---|
| 0x608 | cached RGB power mode (fn8) | read at start, set to 1 or 3 later |
| 0x648 (u16) | p0 = inactivity timeout, seconds | `Power_Saving.inactivity.seconds`, or fn7 read-back |
| 0x64a (u16) | p1 = sleep delay after inactivity, seconds | see §3.2 |
| 0x64c (u16) | off-ramp seconds | from `GetNvConfig(0x20)`: `p[3]` if `p[2]==1`, else 0 |
| 0x650 | G HUB's own single-shot "8071_sleep" timer | `_ensure_sleep_timer` 0x101af0f6c, name string at 0x1030d97b0 |
| 0x658 (bool) | "currently inactive" latch | |

### 2.1 Start-up and take-over: `start()` at 0x101af03e0

These steps run in order:

1. `GetRgbPowerMode` → `[0x608]`. Request: fn8 `[00]`.
2. `GetRgbPowerModeConfig(&flags, &[0x648])`. Request: fn7 `[00 00 00 00 00 00]`. If this succeeds, G HUB arms its sleep timer object.
3. If NV capability bit 0x20 is present (`[0x5d4]` bit 5), `GetNvConfig(0x20)` sends fn3 `[00 00 20]`. The reply sets `[0x64c]`, the off-ramp.
4. **Only in host mode** (`_is_host_mode()`):
   - `GetSWControl` sends fn5 `[00 00 00]`. G HUB logs "Current SW Control Flags: %d" (string at 0x1030d9427).
   - If those flags are **not** 3: it logs "Setting SW Control Flags to: 3" and sends `SetSWControl(3, 7)`, which is fn5 `[01 03 07]`. Then, if `[0x326]` is set, it sends `SetRgbPowerModeConfig(0, [0x648])`, which is fn7 `[01 00 00 p0hi p0lo p1hi p1lo]`. That writes back the timers it just read, with flags = 0.
   - If they already are 3, it sends neither.

   ```
   101af0584  ldr x8,[x8,#0x50]   ; GetSWControl
   101af06ec  ldr w8,[sp,#0x5c] ; cmp w8,#3 ; b.eq skip
   101af0844  ldr x8,[x8,#0x58]   ; SetSWControl
   101af0848  mov w1,#0x3
   101af084c  mov w2,#0x7
   101af0854  ldrb w8,[x19,#0x326] ; cbz -> skip
   101af0860  ldr w2,[x19,#0x648]   ; p0 | p1<<16
   101af0868  ldr x8,[x8,#0x78]     ; SetRgbPowerModeConfig
   101af086c  mov w1,#0x0           ; flags = 0
   ```

5. After that, the lighting engine applies the profile's effect with fn1 (§4).

The `7D 01 00 …` seen in the G HUB capture is consistent with step 4's fn7 set (**inferred**).

### 2.2 Event 1: `onUserActivity` at 0x101af82a8

```
101af82d0  ldrb w25,[x8]                 ; code = p[0]
101af82e4  bl _is_host_mode              ; not host mode -> do nothing
101af8468  ldr x8,[x8,#0x58]             ; SetSWControl
101af846c  cbz w25, idle_path
           ; ---- code != 0 (active) ----
101af8470  mov w1,#3 ; mov w2,#5 ; blr   -> fn5 [01 03 05]
101af847c  ldrb w8,[x19,#0x658] ; cbz -> return       (was not inactive)
101af8484  strb wzr,[x19,#0x658]
101af8494  if [0x648]!=0: send_lighting_mode(POWER_SAVING=3, DEVICE_INACTIVITY=4, false)
101af84b4  Timer::Stop()                 ; cancel own sleep timer
101af84bc  if [0x64c]!=0: emit "stop off-ramp" signal
101af84e0  send_lighting_mode(SLEEP=8, DEVICE_INACTIVITY=4, false)
           ; ---- code == 0 (inactive) ----
101af84e8  mov w1,#3 ; mov w2,#3 ; blr   -> fn5 [01 03 03]
101af84f4  ldrb w8,[x19,#0x658] ; cbnz -> return      (already inactive)
101af8528  strb #1,[x19,#0x658]
101af8538  if [0x648]!=0: send_lighting_mode(POWER_SAVING=3, DEVICE_INACTIVITY=4, true)
101af8550  if [0x64a]!=0: Timer::Start([0x64a]*1000 ms)   ; own sleep timer
```

The enum names come from the `lighting_support.proto` descriptor: `Lighting.Mode.Control` has `POWER_SAVING=3` and `SLEEP=8`, and `Lighting.Mode.Source` has `DEVICE_INACTIVITY=4`.

**Key facts read from this code:**
- **G HUB acknowledges every event 1 with fn5, and it does so before checking its own latch.**
  - `10 00` is always answered with `[01 03 03]`.
  - `10 01` (any non-zero code) is always answered with `[01 03 05]`.
  - Duplicate events get the same acknowledgement again.
- There is no rate limiting or debouncing.
- Apart from these acknowledgements, G HUB sends fn5 only at take-over (`[01 03 07]`) and at shutdown (`[01 00 00]`). **G HUB does not send fn5 when the colour changes.**
- The effect re-send that follows does not happen inside this handler. It comes from the lighting-mode change, which works as follows:
  - `send_lighting_mode` (0x101fb264c) emits a `Lighting_Mode` signal.
  - `lighting_mode_controller::on_set_lighting_mode` (0x101f97504) recomputes brightness with `_brightness()` (0x101f96c74).
  - When `POWER_SAVING` is active, `_brightness` multiplies the user brightness by the power-saving brightness, `fmul s8, s8, s0` at 0x101f96fac with `s0 = [0x560]` (default 0.5).
  - If the brightness changed, the controller emits `Signal<float>`, and the effect is re-sent through fn1 with scaled colour or intensity.
- This is why the capture shows `03 03` then `1D` (the dimmed effect), and `03 05` then `1D` (the full effect).
- **Inferred:** if power-saving brightness were 1.0, there would be no brightness change. Then G HUB would send only the fn5 acknowledgement, with no fn1.

### 2.3 G HUB's own timers

**Inactivity dimming.** The keyboard measures this, not G HUB. G HUB only reacts to the `10 00` event.

**Sleep.** This is G HUB's own single-shot timer:
- It starts at `10 00`, with a duration of `[0x64a]` seconds.
- `on_sleep` (0x101afa68c) runs when it fires:
  - If there is an off-ramp and the effect is streaming, G HUB fades out first.
  - Otherwise it calls `send_lighting_mode(SLEEP, DEVICE_INACTIVITY, true)`.
- That leads to `on_lighting_mode_changed(SLEEP)` (0x101af7440). It calls `turn_off_lighting()`, which sends the OFF effect with fn1. Then, if the cached power mode is not 3, it calls `SetRgbPowerMode(3)`, which is fn8 `[01 03]`.
- Any other mode change, including waking, calls `SetRgbPowerMode(1)` (fn8 `[01 01]`) if the cached mode is not 1.

```
101af7470  cmp w21,#8 (SLEEP)
101af7498  bl turn_off_lighting            ; if off-ramp == 0
101af74bc  ldr x8,[x8,#0x88] ; mov w1,#3   ; SetRgbPowerMode(3)
101af7508  ldr x8,[x8,#0x88] ; mov w1,#1   ; SetRgbPowerMode(1)  (non-SLEEP)
```

### 2.4 Effect changes

The engine calls `_set_zone_effect` (0x101af64f8) or `_set_state` (0x101af5100). Both send only fn1 through `SetEffectByIndex_Async`. There is no fn5, fn7 or fn8 around it.

### 2.5 Shutdown and hand-back: `stop()` at 0x101af110c

1. `GetSWControl`. If the flags are non-zero, G HUB logs "Resetting SW Control Flags to 0" (string at 0x1030d9482) and sends `SetSWControl(0, 0)`, which is fn5 `[01 00 00]`.
2. It stops its timers and clears its POWER_SAVING and SLEEP modes.

---

## 3. Request parameters

### 3.1 fn5 SetSWControl `[01, a, b]`

**Byte 0.** It is fixed to 01 (set). Get uses 00.

**`a` (arg1).** G HUB's log calls it "SW Control Flags":
- G HUB only ever writes 3 (take-over and every acknowledgement) or 0 (hand-back to firmware).
- It treats a read-back of exactly 3 as "already host-controlled" and skips take-over.
- **Inferred:** two bits, both set for full host control. One is likely "effects" and the other "power-saving / activity handling". Not in binary.

**`b` (arg2).** G HUB writes three values:
- 7 at take-over;
- 5 as the acknowledgement of an "active" event (`10 01`);
- 3 as the acknowledgement of an "inactive" event (`10 00`).

Bit 0 is always set. Bit 2 (0x04) is set while G HUB believes the user is active. Bit 1 (0x02) is set while it believes the user is inactive. 7 sets both.

The firmware meaning is **not in the binary**. Two readings fit G HUB's code:
- **(A) Notification arming.** Bit 1 means "report the next wake (`10 01`)", and bit 2 means "report the next inactivity (`10 00`)". This is an edge-triggered handshake. Each event is acknowledged by arming the opposite edge.
- **(B) Ownership per state.** Bit 2 means "the host drives lighting while active", and bit 1 means "the host drives lighting while inactive". The keyboard keeps re-requesting with event 1 until the host takes the state it has entered.

The field observations (§5) fit (A) for the retries and the missing `10 01`. Only (B) also explains "colours stopped applying" and "turned blue". In both readings, the correct host behaviour is the same: **answer `10 00` with `[01 03 03]` and `10 01` with `[01 03 05]`, every time, and at no other time.**

The sister feature 0x0600 (`feature_c0600_lighting_effects::onUserActivityEvent`, 0x101cf49e8) uses the same pairs:
- `{3,5}` from a constant at 0x102a7c6e0 (`03 00 00 00 05 00 00 00`);
- `{3,3}` from `movi.2s v0,#3`.

So these values are a Logitech convention shared by both features, not specific to the G515.

### 3.2 fn7 SetRgbPowerModeConfig `[01, flagsHi, flagsLo, p0Hi, p0Lo, p1Hi, p1Lo]`

The layout was read from 0x101504208, and the get-reply parse from 0x1015040f0.

**`flags` (u16).** G HUB **always writes 0**:
- `mov w1,#0` at 0x101af086c in `start`;
- `mov w1,#0` at 0x101af7804 in `_set_power_saving_settings`.

**`p0` (u16, seconds).** This is the inactivity timeout. In `_set_power_saving_settings` (0x101af7738), it is `Power_Saving.inactivity.seconds`. At take-over it is whatever was read back. **Inferred:** this is when the keyboard emits `10 00`.

**`p1` (u16, seconds).** This is the sleep delay. If `Power_Saving.sleep.seconds` is non-zero, `p1 = max(sleep − offRamp, 1)`. If it is 0 (sleep disabled), `p1 = 0`:

```
101af77c4  ldrh w9,[x19,#0x64c]     ; off-ramp
101af77c8  sub  w8,w8,w9            ; sleep - offramp
101af77cc  cmp w8,#1 ; csinc w8,w8,wzr,gt   ; min 1
101af77d4  strh w8,[x19,#0x64a]
101af77f4  ... SetRgbPowerModeConfig(0, [0x648])   ; only if host mode and [0x326]
```

G HUB also uses p1 itself, as the delay for its own sleep timer after `10 00` (§2.3).

**Defaults.**
- `logi::devices::power_saving_default()` (0x101f94cf0) sets brightness `0x3f000000` = 0.5, inactivity `0x3c` = 60 s and sleep `0x12c` = 300 s.
- The G515's stored settings in `~/Library/Application Support/LGHUB/settings.db` (table `data`, read from a copy) are:
  ```
  /lighting/g515lstkl/power_saving/brightness       = 0.5
  /lighting/g515lstkl/power_saving/inactivity/seconds = 60
  /lighting/g515lstkl/power_saving/sleep/seconds      = 300
  /lighting_sleep = true
  ```
- So G HUB writes `11 01 09 7x 01 00 00 00 3C 01 2C`, assuming an off-ramp of 0. This matches the keyboard's own read-back of `00 00 00 00 3C 01 2C`.

### 3.3 fn8 SetRgbPowerMode `[01, mode]`

G HUB writes:
- 3 on SLEEP;
- 1 on leaving SLEEP, or any other mode change, but only if the cached mode differs.

`_set_zone_effect` adds 0x04 to the effect flag byte when the cached mode is 2 (§4). G HUB itself never writes 2. **Inferred:** mode 1 is normal, mode 3 is lights-off or sleep, and mode 2 is a firmware power-save state.

### 3.4 fn3 NV config capabilities used

G HUB reads or writes these NV config capabilities:

| capability | used by |
|---|---|
| 0x20 | off-ramp, read at start |
| 0x10 | "active dimming", UI handler `on_active_dimming_handler` 0x101af3b18 |
| 0x100 | interaction effects, 0x101af3cd4 |
| 0x08 | DPI lighting |

None of them is written in the steady-state hold path.

---

## 4. fn1 SetEffectByIndex: the full payload

**Payload: `[cluster, effectIndex, P0 … P9, F]`, which is 13 bytes.**

- `cluster` and `effectIndex` are positions in the device's own lists, which G HUB enumerates with fn0. `effectIndex` is **not** the effect ID; map each ID to its index with `GetEffectInfo` (reply `p[2..3]`).
- `P0..P9` are 10 parameter bytes from `get_raw_effect_params` (0x101af69a0), which allocates a 10-byte vector: `mov w0,#0xa`.
- **`F`, the 13th byte, is appended by `_set_zone_effect`:**

  ```
  101af6770  bl  get_raw_effect_params        ; 10 bytes
  101af6774  ldrb w8,[sp,#0x88]               ; Effect.persistent (proto field 3, +0x18)
  101af677c  mov w8,#1 ; cinc w8,w8,ne        ; F = persistent ? 2 : 1
  101af6784  ldr w9,[x19,#0x608]              ; cached RGB power mode
  101af6788  orr w10,w8,#4 ; cmp w9,#2
  101af6790  csel w26,w10,w8,eq               ; |= 4 if power mode == 2
  101af67a0  strb w26,[x20],#1                ; push_back(F)
  101af6904  ldr x9,[x8,#0x38]                ; SetEffectByIndex_Async(cluster, idx, bytes)
  ```

  `_set_state`, the software or zone colour path, does the same:
  - it builds 11 bytes `[R,G,B,02,0,0,0,0,0,0,F]`;
  - F is `cinc` of the bool argument, so 1 or 2 (0x101af5170–0x101af5178 and 0x101af5440).

- **So G HUB's fn1 payload is 13 bytes. F = 01 for every normal, non-persistent effect.**
  - The G515's default card says `"persistent": false` (depot `defaults_override.json`).
  - F = 02 is used only when `Effect.persistent` is true.
- The "12 bytes, no persist byte" impression could not be checked from a replies-only capture. The binary shows 13 bytes.
- **Inferred:** F=01 means "apply, RAM only" and F=02 means "apply and save". The AeronTools comment calling 0x01 "persist across power-off" is the opposite of how G HUB uses it.

### Parameter layouts

Effect IDs are mapped in `get_effect_proto` (0x101af8958, jump table at 0x102d9cf2a). The parameters come from the matching branch of `get_raw_effect_params` (jump table at 0x102d9cef6, keyed by proto `Effect.Id`).

`b` is the current brightness (`[this+0x430]`, user brightness × power-saving factor). `intensity` and `saturation` are proto floats.

| Effect (device ID → proto) | P0 | P1 | P2 | P3 | P4 | P5 | P6 | P7 | P8 | P9 |
|---|---|---|---|---|---|---|---|---|---|---|
| Off `0x00` → OFF | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Fixed `0x01` → FIXED | R·b | G·b | B·b | **02** | 0 | 0 | 0 | 0 | 0 | 0 |
| Breathing `0x0A` → BREATHING | R | G | B | period hi | period lo | 0 | intensity·100·b (min 1) | 0 | 0 | 0 |
| Cycle `0x03` → CYCLE | 0 | 0 | 0 | 0 | 0 | period hi | period lo | intensity·100·b (min 1) | 0 | 0 |
| Wave `0x04` → COLORWAVE | 0 | 0 | 0 | 0 | 0 | 0 | **period lo** | dir | intensity·100·b (min 1) | **period hi** |
| Cycle-S `0x15` → COLOR_CYCLE_S | 0 | saturation (0–255) | 0 | 0 | 0 | 0 | period hi | period lo | intensity·100·b (min 1) | 0 |
| Wave-S `0x16` → COLORWAVE_S | 0 | saturation (0–255) | 0 | 0 | 0 | 0 | period hi | period lo | intensity·100·b (min 1) | dir |

**Evidence for each row:**
- **Fixed:** branch at 0x101af6c14. The colour is scaled by `b` (`ucvtf/fmul s8`). `mov w8,#2 ; strb w8,[x19,#3]` sets P3 = 02 on every fixed write. **Inferred:** Solaar calls this byte "ramp", with 2 meaning no ramp. That would make it the "no fade on change" byte.
- **Breathing:** branch at 0x101af6d4c. The colour is **not** scaled; `b` goes into intensity.
- **Cycle:** branch at 0x101af6cb0.
- **Wave:** branch at 0x101af6d08. The period is split across P6 (low byte) and P9 (high byte). The reverse parse at 0x101af8f94 does `[9]<<8 | [6]`.
- **Cycle-S:** branch at 0x101af706c. The reverse parse at 0x101af91ec stores P1 as a raw 0–255 float.
- **Wave-S:** branch at 0x101af70e8.
- **Direction byte** (table at 0x102d9e308 = `01 02 03 04 05 06 07 08 01 06`): proto HORIZONTAL…CENTER_IN (1–8) map to 1–8, DEFAULT(9) maps to 1 and REVERSE(10) maps to 6. Anything else becomes 0.

---

## 5. The observations explained

### 5.1 Why the keyboard sends `10 00` about 0.1 s after each colour change

AeronTools sends fn5 `[01 03 05]` before **every** fn1. See `write_g_keyboard_effect` in `core/engine/src/hid_devices/logitech/writes.rs`. G HUB never does this (§2.1, §2.4).

**Inferred:** `03 05` re-arms "host handles active / report inactivity" (bit 2). The keyboard is still in its inactive state, because no `[01 03 03]` acknowledgement of an earlier `10 00` was ever sent. So it reports `10 00` again straight away.

The keyboard can be "inactive" without a 60 s idle because the inactive state was never acknowledged and cleared. The app has only ever answered with `03 05`.

### 5.2 Why the old app saw `10 00` repeated with doubling gaps

`10 00` was answered with `[01 03 05]` instead of G HUB's `[01 03 03]`. **Inferred:** the firmware retransmits the event with exponential back-off until it gets the matching acknowledgement, then gives up.

### 5.3 Why answering `10 00` with `01 03 03` plus an effect turned the keyboard blue

**Not determinable from the binary.** G HUB does exactly this: `03 03`, then a dimmed fn1.

**Inferred**, under reading (B) of §3.1: after `03 03` the host owns only the inactive state. On the next key press the keyboard turns active, shows its onboard profile (blue) and asks with `10 01`.

AeronTools treats `10 01` like `10 00`, and rate-limits its answers to "a few per window" (`take_lighting_back` in `core/engine/src/hid_input.rs`). So the `[01 03 05]` that G HUB would send at once was skipped or delayed, and the keyboard stayed blue.

A second difference: AeronTools' fixed effect sends P3 = 00 instead of G HUB's 02.

### 5.4 Why `10 01` is often missing after an idle period

The app answered `10 00` with `03 05`, never `03 03`. Under either reading this leaves the keyboard not armed or not needing to report the wake edge. G HUB always answers `10 00` with `03 03`, and its capture shows `10 01` 80 ms after the key press.

### 5.5 Why zero timers made it report idle at once

fn7 p0 is the inactivity timeout in seconds (§3.2), so p0 = 0 means "inactive immediately". The report then follows about 1 s after each change, which is **inferred** to be the firmware's tick.

"Colours stopped applying" is **inferred** to follow from p1 = 0 and/or the keyboard being permanently inactive while the host only claimed the active state (`03 05`). G HUB never writes p0 = 0. It writes p1 = 0 only when sleep is disabled.

### 5.6 The ~22 s idle seen with G HUB

This is **unexplained by the binary**. G HUB writes p0 = 60 for this keyboard. Possibly the last real keyboard activity was earlier than assumed.

### 5.7 The 0x1B05 fn1 reply next to colour changes

0x1B05 fn1 is `getSetPowerOnParams` (0x10146a128). There are no references to 0x1B05 anywhere in the 0x8071 logic, the lighting interface or the mode-controller code. It is unrelated to holding lighting (**inferred**: profile or input-preset traffic that happened to coincide).

### 5.8 Brightness feature 0x8040

0x8040 is not involved. Power-saving dimming is done by re-sending fn1 with scaled colour or intensity (§2.2). There are no 0x8040 calls in the 0x8071, `lighting_interface` or `lighting_mode_controller` code.

---

## 6. Recipe: hold a chosen effect with no flash

Addresses assume device index 01, 0x8071 at feature index 09 and the app's software ID `x`. So function n is `n<<4 | x`, for example `5B` for fn5 with swid 0xB. Use long reports (`11`). Pad to 20 bytes with zeros.

| # | When | Send | Confidence | Source |
|---|---|---|---|---|
| 0 | Once, after discovery | fn0 `GetEffectInfo(0, i)` for each i to map effect ID → index. Cache it. | High | 0x101502540, 0x101af8958 |
| 1 | Take-over | fn5 get `11 01 09 5x 00 00 00`. If reply `p[1] != 03`: fn5 set `11 01 09 5x 01 03 07` | High (it is what G HUB sends) | `start` 0x101af06ec–0x101af0850 |
| 2 | Take-over, right after 1 | fn7 get `11 01 09 7x 00 00 00 00 00 00`, then fn7 set with flags 0 and the timers read back, normally `11 01 09 7x 01 00 00 00 3C 01 2C`. **Never write p0 = 0.** You may skip this if you do not change the timers. | High for the bytes. Medium that it is needed. | 0x101af0860–0x101af0870, 0x101504208 |
| 3 | Take-over, then on every user colour change | fn1 only: `11 01 09 1x 00 <idx> P0..P9 01`. Fixed: `R G B 02 00 00 00 00 00 00`, then F = `01`. **Do not send fn5 before it.** | High (bytes). High (no fn5 on change). Medium that P3 = 02 removes a fade. | §4; `_set_zone_effect` 0x101af64f8 |
| 4 | On `11 01 09 10 00 …` (inactive) | Immediately, every time, with no rate limit: `11 01 09 5x 01 03 03`. Then, to hold the colour undimmed, re-send the same fn1 from step 3. G HUB sends it scaled by 0.5 here. | High for the acknowledgement. Medium for the re-send being needed and invisible. **Inferred:** with P3=02 for fixed it should not flash. Animated effects may restart. | `onUserActivity` 0x101af84e8; dim path through `_brightness` 0x101f96fac |
| 5 | On `11 01 09 10 01 …` (or any non-zero code) | Immediately, every time: `11 01 09 5x 01 03 05`, then re-send the fn1 from step 3. If you ever sent fn8 `[01 03]` (sleep), first send fn8 `11 01 09 8x 01 01`. | High for the acknowledgement. Medium for the re-send. | 0x101af8470; `on_lighting_mode_changed` 0x101af7508 |
| 6 | On `11 01 09 00 cc hh ll` (event 0) | Nothing. Optionally fn6 `11 01 09 6x cc 00 hh ll` to resync; G HUB sends that only when drifting more than 1 %. | High that ignoring is safe for one device (**inferred**) | `onSyncReport` 0x101af81b0 |
| 7 | Optional own sleep | After `10 00`, wait p1 seconds and send OFF (fn1, effect 0x00, zeros, F=01) plus fn8 `01 03`. Undo at step 5. Skip it to keep the light on. | Medium | `on_sleep` 0x101afa68c, 0x101af7470 |
| 8 | App quits or releases the keyboard | `11 01 09 5x 01 00 00` (hand back to onboard) | High | `stop` 0x101af1344 |

**What to change in AeronTools, compared with G HUB:**
1. Stop sending `[01 03 05]` with every effect write.
2. Answer `10 00` with `01 03 03`, not `03 05`. Answer `10 01` with `01 03 05`.
3. Answer every event at once. Remove the debounce and window limit for these acknowledgements.
4. Use P3 = 02 for Fixed.
5. Keep F = 01. That is G HUB's non-persistent value.

Cycle-S and Wave-S layouts already match G HUB's (`0x15` and `0x16`, P1 = FF, P6..P7 period, P8 intensity, P9 direction).

---

## 7. Open questions (not answerable from G HUB's code)

1. The firmware meaning of fn5 arg2 bits 1 and 2: reading (A) or (B) in §3.1. A one-off test settles it: from the active state, send `01 03 03` without an effect and press a key. Blue would mean (B).
2. Whether re-sending an identical fn1 after each acknowledgement is visible. With P3 = 02 for Fixed, it should not be. Animated effects may restart their phase.
3. The meaning of `a` = 3 (two flags) and of fn8 mode 2.
4. Which device flag `[0x326]` is. It gates G HUB's fn7 writes; the `7D` reply in the capture shows it is set on the G515. It is likely `Lighting.Support.power_saving_effect` or `use_fw_inactivity_lighting`, but the struct offset was not resolved.
5. The ~22 s idle seen under G HUB, against p0 = 60.
6. The off-ramp value (`GetNvConfig(0x20)`) on this G515. If non-zero, G HUB writes p1 = 300 − offRamp, not 300.
