# Server architecture

The Rust workspace uses the edition and minimum toolchain in the root Cargo manifest.

- The server binary parses CLI options and owns process signals. The server library exposes ServerConfig, spawn_server and RunningServer.
- The runtime binds game, relay and optional GM listeners before launching a supervisor. A failed bind releases previously opened sockets. Await shutdown to stop accepting, disconnect active sessions, wait up to five seconds for connection cleanup and cancel outstanding fishing jobs.
- The frontend owns transport, relay and the GM bridge. Each connection owns its writer. Dispatch checks authentication before routing to domain handlers.
- Handlers decode requests and coordinate game rules, shared state and persistence. The game modules implement rules. The state modules own live characters, rooms and activities.
- The database crate owns SQLite persistence. The assets crate loads normalized tables from disk. The protocol and crypto crates handle message representation and transport primitives. Codegen reads the schema sources.
- HeadlessClient exercises the same server library as the launcher process. Integration tests use ephemeral loopback ports. The lifecycle tests cover a busy GM port and restart with live connections.

## Performance and ownership review

Town movement uses a client-generated `0x4D` revision inside a peer
payload. The current clients emit revisions about every 215 ms with the
100 ms shim throttle. In an isolated Windows loopback run of the real
relay path with two headless connections, the median send-to-receive time
was 0.26–0.27 ms with synchronous wire capture and 0.059 ms with capture
disabled. The 95th percentiles were 0.42–0.43 ms and 0.07–0.11 ms
respectively (two runs of 280 measured messages per mode, sequential
sends). This measures the two-peer forwarding path without contention
or client rendering.

1. **Town playback.** Timestamp the client eligibility check
, revision enqueue, and receiver apply
   before changing another timer. Measure sender and receiver intervals
   during continuous movement and after direction changes. Any
   interpolation should target the client consumer of actual peer
   revisions.
2. **Opcode ownership.** The startup registry validates unique ownership
   and dispatches every request through a uniform async signature. The
   game connection owns its authenticated account and selected character.
   Quest, stall, arena, and pet requests use their client opcodes.
3. **Lobby and instance lifecycle.** World presence is indexed by
   `(square, layer)` for town fan-out. The next step is to let each dungeon
   instance own its membership, room state, and lifecycle commands. Resolve session
   identity at the boundary, then enqueue typed joins and departures
   for the owner. NexusForever's `MapManager` drains pending admissions
   before updating maps, and its entity command handler forwards to the
   controlled entity's movement manager. MHServerEmu drains network input
   ahead of fixed-step simulation and uses per-connection area of
   interest. Use these boundaries first for shared rooms and despawn
   ordering. Town can keep its existing peer protocol.
   [NexusForever MapManager](https://github.com/NexusForever/NexusForever/blob/43004fc8bdd8769342cd59783315f6dd484b1394/Source/NexusForever.Game/Map/MapManager.cs)
   [NexusForever movement entry](https://github.com/NexusForever/NexusForever/blob/43004fc8bdd8769342cd59783315f6dd484b1394/Source/NexusForever.WorldServer/Network/Message/Handler/Entity/ClientEntityCommandHandler.cs)
   [MHServerEmu update loop](https://github.com/Crypto137/MHServerEmu/blob/1a309e526a74b2066ea6705e7ca4e17c4ba32489/src/MHServerEmu.Games/Game.cs#L207)
   [MHServerEmu AreaOfInterest](https://github.com/Crypto137/MHServerEmu/blob/1a309e526a74b2066ea6705e7ca4e17c4ba32489/src/MHServerEmu.Games/Network/AreaOfInterest.cs#L97)
4. **Relay and persistence under load.** Track event-loop delay, outgoing
   buffer size, fan-out and database flush time. Move optional packet
   capture off the hot path with a bounded queue and drop counter,
   preserving gameplay messages and diagnostic ordering. Relay roster
   updates are serialized once per join. Replace whole-cache saves with
   explicit dirty records, preserving atomic trade or inventory changes
   across characters. Keep these changes independently measurable.
