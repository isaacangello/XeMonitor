const std = @import("std");
const builtin = @import("builtin");
const testing = std.testing;

const c = @cImport({
    @cDefine("_GNU_SOURCE", "1");
    @cInclude("fcntl.h");
    @cInclude("unistd.h");
    @cInclude("termios.h");
    @cInclude("sys/ioctl.h");
    @cInclude("sys/socket.h");
    @cInclude("netinet/in.h");
    @cInclude("arpa/inet.h");
    @cInclude("pthread.h");
    @cInclude("time.h");
});

const Timespec = extern struct {
    tv_sec: isize,
    tv_nsec: isize,
};

fn sleepNs(ns: u64) void {
    var req = Timespec{
        .tv_sec = @intCast(ns / std.time.ns_per_s),
        .tv_nsec = @intCast(ns % std.time.ns_per_s),
    };
    _ = c.nanosleep(@ptrCast(&req), null);
}

const Mutex = struct {
    inner: c.pthread_mutex_t = std.mem.zeroes(c.pthread_mutex_t),

    fn lock(self: *Mutex) void {
        _ = c.pthread_mutex_lock(&self.inner);
    }

    fn unlock(self: *Mutex) void {
        _ = c.pthread_mutex_unlock(&self.inner);
    }
};

const TCP_PORT: u16 = 9000;
/// Porta HTTP/SSE para GUI/dashboard. Padrao 9001 (TCP+1); se ocupada,
/// tenta 9002..9010 automaticamente. Use --http-port para fixar.
const HTTP_PORT_DEFAULT: u16 = TCP_PORT + 1;
/// Faixa para auto-fallback quando a porta padrao estiver ocupada.
const HTTP_PORT_FALLBACK_END: u16 = 9010;
const BAUD_DEFAULT: u32 = 115200;
const SERIAL_DEFAULT = "/dev/ttyUSB0";
const CONFIG_PATH = "/etc/xemonitor/bridge.conf";
/// Device serial ativo. Pode ser sobrescrito por --device, arquivo de config ou autoDetectSerial().
var serial_device: []const u8 = SERIAL_DEFAULT;
/// Baud rate serial. Pode ser sobrescrito por --baud ou arquivo de config.
var serial_baud: u32 = BAUD_DEFAULT;
const CODE_MAX = 256;
const TIOCM_DTR: c_int = 0x002;
const TIOCM_RTS: c_int = 0x004;
const TIOCM_CTS: c_int = 0x020;
const TIOCM_LE: c_int = 0x001;
const TIOCM_DSR: c_int = 0x100;
const TIOCM_CAR: c_int = 0x040;
const TIOCM_RNG: c_int = 0x080;
const TIOCM_GET: c_ulong = 0x5415;
const TIOCM_BIS: c_ulong = 0x5416; // TIOCMBIS (set bits) — 0x5417 é TIOCMBIC (clear)

/// Versao do bridge, injetada via `@import("build_options")` (build.zig -> addOptions).
/// Default "dev" se o modulo nao estiver disponivel (build manual via `zig run`).
const build_options = @import("build_options");
const BRIDGE_VERSION: []const u8 = build_options.version;
/// Contador de build (3+ digitos), injetado via build_options.build.
const BRIDGE_BUILD: []const u8 = build_options.build;
/// Target fixo do bridge (sempre x86_64-musl).
const BRIDGE_ARCH: []const u8 = build_options.arch;

/// Versao completa no formato `MAJOR.MINOR.PATCH.bridge_build` (machine-readable).
/// Ex.: "0.8.0.001".
fn versionFull() []const u8 {
    // Concatena BRIDGE_VERSION + "." + BRIDGE_BUILD uma unica vez (estatico).
    // Usado por --print-version e pelo nome do miniroot estatico.
    return BRIDGE_VERSION ++ "." ++ BRIDGE_BUILD;
}

var verbose: bool = false;
/// Porta HTTP efetivamente bindada (com fallback se a padrao estiver ocupada).
/// Setada em runHttpMode antes do accept loop. Lida por --print-http-port.
var http_port_effective: u16 = HTTP_PORT_DEFAULT;

/// Auto-detecta o device USB-serial. Ordem:
///   1) /dev/serial/by-id/*  (symlinks do udev; mais estavel entre reboots)
///   2) /dev/ttyUSB*         (CH340, FTDI, etc.)
///   3) /dev/ttyACM*         (CDC ACM)
///   4) /dev/ttyUSB0         (fallback hardcoded)
/// Retorna o path alocado em `alloc`. Caller deve liberar.
fn autoDetectSerial(io: std.Io, alloc: std.mem.Allocator) []u8 {
    const BY_ID = "/dev/serial/by-id";

    // 1) /dev/serial/by-id: tentar cada symlink
    if (std.Io.Dir.cwd().access(io, BY_ID, .{})) |_| {
        var dir = std.Io.Dir.cwd().openDir(io, BY_ID, .{ .iterate = true }) catch return alloc.dupe(u8, SERIAL_DEFAULT) catch unreachable;
        defer dir.close(io);
        var it = dir.iterate();
        while (it.next(io) catch null) |entry| {
            if (entry.kind != .sym_link) continue;
            const name = entry.name;
            const full = std.fmt.allocPrint(alloc, "{s}/{s}", .{ BY_ID, name }) catch continue;
            const fd = c.open(full.ptr, c.O_RDWR | c.O_NOCTTY | c.O_NONBLOCK);
            if (fd >= 0) {
                _ = c.close(fd);
                return full;
            }
            alloc.free(full);
        }
    } else |_| {}

    // 2 + 3) /dev: varrer ttyUSB* e ttyACM*
    var dev_dir = std.Io.Dir.cwd().openDir(io, "/dev", .{ .iterate = true }) catch return alloc.dupe(u8, SERIAL_DEFAULT) catch unreachable;
    defer dev_dir.close(io);
    var dev_it = dev_dir.iterate();
    while (dev_it.next(io) catch null) |entry| {
        if (entry.kind != .character_device) continue;
        const n = entry.name;
        const ok = std.mem.startsWith(u8, n, "ttyUSB") or std.mem.startsWith(u8, n, "ttyACM");
        if (!ok) continue;
        const full = std.fmt.allocPrint(alloc, "/dev/{s}", .{n}) catch continue;
        const fd = c.open(full.ptr, c.O_RDWR | c.O_NOCTTY | c.O_NONBLOCK);
        if (fd >= 0) {
            _ = c.close(fd);
            return full;
        }
        alloc.free(full);
    }

    // 4) fallback final
    return alloc.dupe(u8, SERIAL_DEFAULT) catch unreachable;
}

fn hexDump(buf: []const u8, out: []u8) []const u8 {
    var n: usize = 0;
    var i: usize = 0;
    while (i < buf.len and n < out.len - 1) : (i += 1) {
        const hi = "0123456789abcdef"[buf[i] >> 4];
        const lo = "0123456789abcdef"[buf[i] & 0xf];
        if (n < out.len - 2) {
            out[n] = hi;
            out[n + 1] = lo;
            n += 2;
        }
        if (n < out.len - 1) {
            out[n] = ' ';
            n += 1;
        }
    }
    if (n > 0) out[n - 1] = 0;
    return out[0..@max(n - 1, 0)];
}

fn printableSum(buf: []const u8, out: []u8) []const u8 {
    var n: usize = 0;
    var i: usize = 0;
    while (i < buf.len and n < out.len - 1) : (i += 1) {
        const ch = buf[i];
        if (ch == '\n' or ch == '\r') {
            if (n < out.len - 2) {
                out[n] = '\\';
                out[n + 1] = if (ch == '\n') 'n' else 'r';
                n += 2;
            }
        } else if (ch >= 32 and ch < 127) {
            out[n] = ch;
            n += 1;
        } else {
            out[n] = '.';
            n += 1;
        }
    }
    out[n] = 0;
    return out[0..n];
}

const index_html = @embedFile("index.html");

const SharedState = struct {
    mutex: Mutex = .{},
    code: [CODE_MAX]u8 = undefined,
    code_len: usize = 0,
    seq: u64 = 0,

    fn update(self: *SharedState, data: []const u8) void {
        self.mutex.lock();
        defer self.mutex.unlock();
        const n = @min(data.len, CODE_MAX);
        @memcpy(self.code[0..n], data[0..n]);
        self.code_len = n;
        self.seq +%= 1;
    }

    fn currentSeq(self: *SharedState) u64 {
        self.mutex.lock();
        defer self.mutex.unlock();
        return self.seq;
    }

    fn readSince(self: *SharedState, buf: []u8, last_seq: *u64) ?[]const u8 {
        self.mutex.lock();
        defer self.mutex.unlock();
        if (self.code_len == 0) return null;
        if (self.seq == last_seq.*) return null;
        const n = @min(self.code_len, buf.len);
        @memcpy(buf[0..n], self.code[0..n]);
        last_seq.* = self.seq;
        return buf[0..n];
    }

    fn get(self: *SharedState, buf: []u8) ?[]const u8 {
        self.mutex.lock();
        defer self.mutex.unlock();
        if (self.code_len == 0) return null;
        const n = @min(self.code_len, buf.len);
        @memcpy(buf[0..n], self.code[0..n]);
        return buf[0..n];
    }

    fn readNew(self: *SharedState, prev: []u8, prev_len: *usize) ?[]const u8 {
        self.mutex.lock();
        defer self.mutex.unlock();
        if (self.code_len == 0) return null;
        if (prev_len.* == self.code_len and std.mem.eql(u8, prev[0..prev_len.*], self.code[0..self.code_len]))
            return null;
        const n = @min(self.code_len, prev.len);
        @memcpy(prev[0..n], self.code[0..n]);
        prev_len.* = self.code_len;
        return prev[0..prev_len.*];
    }
};

const ConfOverride = struct {
    device: ?[]const u8 = null,
    baud: ?u32 = null,
    tcp_port: ?u16 = null,
};

/// Carrega as chaves do arquivo de config `/etc/xemonitor/bridge.conf` (se
/// existir). Formato simples `chave=valor` por linha (opcional # comentario):
///   device=/dev/ttyUSB0
///   baud=115200
///   tcp_port=9000
/// Precedencia: CLI > arquivo de config > default. Chamado no inicio do main,
/// antes do parse de args, que sobrescreve se os flags forem passados.
fn loadConfig(io: anytype, gpa: std.mem.Allocator, out: *ConfOverride) void {
    const raw = std.Io.Dir.cwd().readFileAlloc(io, CONFIG_PATH, gpa, std.Io.Limit.limited(8 * 1024)) catch return;
    std.debug.print("[bridge] loaded config {s}\n", .{CONFIG_PATH});

    var lines = std.mem.splitScalar(u8, raw, '\n');
    while (lines.next()) |line_raw| {
        const line = std.mem.trim(u8, line_raw, " \t\r");
        if (line.len == 0 or line[0] == '#') continue;
        const eq = std.mem.indexOfScalar(u8, line, '=') orelse continue;
        const key = std.mem.trim(u8, line[0..eq], " \t");
        const val = std.mem.trim(u8, line[eq + 1 ..], " \t");
        if (std.mem.eql(u8, key, "device")) {
            out.device = gpa.dupe(u8, val) catch null;
        } else if (std.mem.eql(u8, key, "baud")) {
            out.baud = std.fmt.parseInt(u32, val, 10) catch null;
        } else if (std.mem.eql(u8, key, "tcp_port")) {
            out.tcp_port = std.fmt.parseInt(u16, val, 10) catch null;
        }
    }
    gpa.free(raw);
}

fn usage() void {
    std.debug.print(
        \\XeMonitor Bridge
        \\
        \\Usage:
        \\  bridge                       raw TCP server (default port 9000)
        \\  bridge --tcp-port <n>        raw TCP server on a custom port
        \\  bridge --device <path>       serial device (default: autodetect)
        \\  bridge --baud <rate>         serial baud rate (default: 115200)
        \\  bridge --http                also start HTTP/SSE server (GUI history)
        \\  bridge --http-port <n>       HTTP/SSE port (default: 9001 = TCP+1)
        \\  bridge -s <url>              HTTP server only (e.g. http://0.0.0.0:9001)
        \\  bridge --fake-scan <ms>      push a fake 'TEST<n>' code every <ms> ms
        \\  bridge --verbose              log every serial read (diagnostics)
        \\  bridge --print-device         print autodetected serial path and exit
        \\  bridge --print-http-port      print effective HTTP port and exit
        \\  bridge -h                    show this help
        \\
        \\Config file: /etc/xemonitor/bridge.conf (optional; CLI overrides)
        \\  keys: device=..., baud=..., tcp_port=...
        \\
        \\Examples:
        \\  bridge
        \\  bridge --tcp-port 9001
        \\  bridge --device /dev/serial/by-id/usb-1a86_USB_Serial-if00-port0
        \\  bridge --baud 9600
        \\  bridge -s http://0.0.0.0:9001
        \\  bridge --http --http-port 9001
        \\  bridge --fake-scan 2000
        \\  bridge --verbose
        \\
    , .{});
}

fn configureSerial(fd: c_int) void {
    var t: c.struct_termios = undefined;
    _ = c.tcgetattr(fd, &t);

    {
        const mask = @as(c_uint, c.BRKINT) | @as(c_uint, c.INPCK) | @as(c_uint, c.ISTRIP) | @as(c_uint, c.IXON) | @as(c_uint, c.IXOFF) | @as(c_uint, c.IXANY) | @as(c_uint, c.IGNBRK) | @as(c_uint, c.INLCR) | @as(c_uint, c.IGNCR) | @as(c_uint, c.ICRNL);
        t.c_iflag &= ~mask;
    }
    t.c_oflag &= ~@as(c_uint, c.OPOST);
    {
        const mask = @as(c_uint, c.CSIZE) | @as(c_uint, c.PARENB) | @as(c_uint, c.CSTOPB) | @as(c_uint, c.CRTSCTS);
        t.c_cflag &= ~mask;
    }
    t.c_cflag |= @as(c_uint, c.CS8) | @as(c_uint, c.CREAD) | @as(c_uint, c.CLOCAL);
    {
        const mask = @as(c_uint, c.ICANON) | @as(c_uint, c.ECHO) | @as(c_uint, c.ECHOE) | @as(c_uint, c.ECHOK) | @as(c_uint, c.ECHONL) | @as(c_uint, c.ISIG) | @as(c_uint, c.IEXTEN);
        t.c_lflag &= ~mask;
    }

    t.c_cc[c.VMIN]  = 0;  // retorna ao expirar VTIME mesmo sem dados
    t.c_cc[c.VTIME] = 50; // 50 × 100ms = 5s de silêncio → n=0 → keep-alive DTR/RTS

    _ = c.cfsetispeed(&t, serial_baud);
    _ = c.cfsetospeed(&t, serial_baud);

    _ = c.tcsetattr(fd, c.TCSAFLUSH, &t);
    _ = c.tcflush(fd, c.TCIOFLUSH);

    const dtr_rts: c_int = TIOCM_DTR | TIOCM_RTS;
    if (c.ioctl(fd, TIOCM_BIS, &dtr_rts) != 0) {
        std.debug.print("[bridge] warning: failed to assert DTR+RTS (ioctl TIOCMBIS err={d})\n", .{std.posix.errno(fd)});
        return;
    }

    // Aciona TIOCMBIS e aguarda o driver aplicar as modem lines antes de usar.
    // No ch341-uart o TIOCMGET logo apos o TIOCMBIS ainda reflete o estado
    // anterior (timing); com um pequeno delay o DTR+RTS estabilizam. Sem esse
    // delay o Honeywell 1900 nao transmite (a serial fica muda apesar do
    // scanner bipar). Validado em CachyOS: com sleep(1s) o scan cru em por
    // completo (`7898773920105`) e sem ele nada chega.
    sleepNs(200 * std.time.ns_per_ms);

    // Confirma via TIOCMGET: o driver precisa implementar a leitura do estado
    // das modem lines. Se o driver for cdc_acm (sem suporte), a confirmacao
    // falha e avisamos. Honeywell 1900 so transmite com DTR+RTS ativos.
    var status: c_int = 0;
    if (c.ioctl(fd, TIOCM_GET, &status) == 0) {
        const dtr_set = (status & TIOCM_DTR) != 0;
        const rts_set = (status & TIOCM_RTS) != 0;
        if (dtr_set and rts_set) {
            std.debug.print("[bridge] DTR+RTS: ok (status=0x{x})\n", .{@as(u32, @bitCast(status))});
        } else {
            std.debug.print("[bridge] warning: DTR+RTS nao confirmados (status=0x{x}); o driver pode nao suportar ioctl de modem lines (cdc_acm?). Tente: sudo modprobe ch341\n", .{@as(u32, @bitCast(status))});
        }
    } else {
        std.debug.print("[bridge] warning: TIOCMGET falhou (driver nao suporta modem lines?)\n", .{});
    }
}

fn openSerial() c_int {
    std.debug.print("[bridge] opening {s}...\n", .{serial_device});
    // Abre com O_NONBLOCK para nao travar no carrier detect (DCD): o ch341 nao
    // afirma DCD quando o Honeywell 1900 esta em silencio, e um open() bloqueante
    // fica eternamente em tty_port_block_til_ready (a serial nunca abre e o
    // DTR+RTS nem chega a ser ligado -> scanner mudo). O O_NONBLOCK e limpo logo
    // apos o termios para o read() voltar a usar VMIN/VTIME normalmente.
    const fd = c.open(serial_device.ptr, c.O_RDWR | c.O_NOCTTY | c.O_NONBLOCK);
    if (fd < 0) {
        std.debug.print("[bridge] failed to open serial\n", .{});
        return -1;
    }
    std.debug.print("[bridge] configuring serial {d} 8N1...\n", .{serial_baud});
    configureSerial(fd);
    const fl = c.fcntl(fd, c.F_GETFL);
    if (fl >= 0) _ = c.fcntl(fd, c.F_SETFL, fl & ~@as(c_int, c.O_NONBLOCK));
    return fd;
}

fn serialReaderTask(state: *SharedState) void {
    while (true) {
        const fd = openSerial();
        if (fd < 0) {
            std.debug.print("[bridge] serial unavailable, retrying in 2s...\n", .{});
            sleepNs(2 * std.time.ns_per_s);
            continue;
        }

        var buf: [4096]u8 = undefined;
        // Acumula bytes até \r ou \n antes de atualizar o SharedState.
        // Garante que state.update() receba sempre um barcode completo,
        // mesmo que read() retorne chunks parciais (comum com adaptadores USB).
        var line_buf: [CODE_MAX + 2]u8 = undefined;
        var line_len: usize = 0;
        var failed = false;
        while (true) {
            const n = c.read(fd, &buf, buf.len);
            if (n < 0) {
                std.debug.print("[bridge] serial read error\n", .{});
                failed = true;
                break;
            }
            if (n == 0) {
                // VTIME expirou sem dados. DTR+RTS ja foram afirmados no
                // configureSerial e permanecem firmes (modem lines sao
                // "sticky" no kernel); reafirmar via TIOCMBIS aqui perturba o
                // ch341 e ENGOLIA o frame que chega logo apos o ioctl (loss
                // intermitente: 0 bytes ou 1 byte lixo por scan). O autosuspend
                // do CH340 ja e desativado via udev rule
                // (99-xemonitor-autosuspend.rules), entao o keep-alive e
                // obsoleto. Validado 2026-09-10 (strace: sem keep-alive, scans
                // em pausas >5s leem 100% limpo).
                continue;
            }
            const data = buf[0..@as(usize, @intCast(n))];
            if (verbose) {
                var sum_buf: [128]u8 = undefined;
                const sum = printableSum(data, &sum_buf);
                std.debug.print("[bridge] serial read {d} bytes: '{s}'\n", .{ data.len, sum });
                var hex_buf: [1024]u8 = undefined;
                const hex = hexDump(data, &hex_buf);
                std.debug.print("[bridge] serial read hex: {s}\n", .{hex});
            }
            for (data) |b| {
                if (b == '\r' or b == '\n') {
                    if (line_len > 0) {
                        line_buf[line_len] = '\r';
                        line_buf[line_len + 1] = '\n';
                        state.update(line_buf[0 .. line_len + 2]);
                        line_len = 0;
                    }
                } else if (line_len < CODE_MAX) {
                    line_buf[line_len] = b;
                    line_len += 1;
                }
            }
        }
        _ = c.close(fd);
        if (failed) sleepNs(500 * std.time.ns_per_ms);
    }
}

fn fakeScanTask(state: *SharedState, interval_ms: u64) void {
    var n: u64 = 0;
    var buf: [64]u8 = undefined;
    while (true) {
        n +%= 1;
        const code = std.fmt.bufPrint(&buf, "TEST{d}\r\n", .{n}) catch continue;
        std.debug.print("[bridge] fake-scan: {s}", .{code});
        state.update(code);
        sleepNs(interval_ms * std.time.ns_per_ms);
    }
}

fn spawnSourceTasks(state: *SharedState, fake_scan_ms: ?u64) !void {
    if (fake_scan_ms) |ms| {
        std.debug.print("[bridge] fake-scan mode enabled (interval {d} ms)\n", .{ms});
        const fake_thread = try std.Thread.spawn(.{}, fakeScanTask, .{ state, ms });
        fake_thread.detach();
        return;
    }

    const reader_thread = try std.Thread.spawn(.{}, serialReaderTask, .{state});
    reader_thread.detach();
}

// ---- raw TCP mode (default) ----

const SockAddrIn = extern struct {
    sin_family: u16 = c.AF_INET,
    sin_port: u16 = undefined,
    sin_addr: extern struct { s_addr: u32 } = .{ .s_addr = 0 },
    sin_zero: [8]u8 = [_]u8{0} ** 8,
};

fn listenOn(host: []const u8, port: u16) !c_int {
    const fd = c.socket(c.AF_INET, c.SOCK_STREAM, 0);
    if (fd < 0) return error.SocketFailed;

    const opt: c_int = 1;
    _ = c.setsockopt(fd, c.SOL_SOCKET, c.SO_REUSEADDR, &opt, @sizeOf(c_int));

    var addr = SockAddrIn{ .sin_port = std.mem.nativeToBig(u16, port) };
    if (host.len > 0 and !std.mem.eql(u8, host, "0.0.0.0")) {
        var host_buf: [128]u8 = undefined;
        const host_z = std.fmt.bufPrintZ(&host_buf, "{s}", .{host}) catch unreachable;
        if (c.inet_pton(c.AF_INET, host_z.ptr, &addr.sin_addr.s_addr) != 1) {
            _ = c.close(fd);
            return error.InvalidHost;
        }
    }

    if (c.bind(fd, @ptrCast(&addr), @sizeOf(SockAddrIn)) < 0) {
        _ = c.close(fd);
        return error.BindFailed;
    }
    if (c.listen(fd, 128) < 0) {
        _ = c.close(fd);
        return error.ListenFailed;
    }
    return fd;
}

fn handleTcpConnection(fd: c_int, state: *SharedState) void {
    defer _ = c.close(fd);

    var last_seq: u64 = state.currentSeq();
    var buf: [CODE_MAX]u8 = undefined;

    while (true) {
        if (state.readSince(&buf, &last_seq)) |data| {
            if (c.write(fd, data.ptr, data.len) < 0) break;
        }
        sleepNs(20 * std.time.ns_per_ms);
    }
}

fn runTcpMode(port: u16, fake_scan_ms: ?u64) !void {
    std.debug.print("[bridge] starting TCP server on 0.0.0.0:{d}...\n", .{port});
    const fd = try listenOn("0.0.0.0", port);
    defer _ = c.close(fd);

    var state = SharedState{};
    try spawnSourceTasks(&state, fake_scan_ms);

    while (true) {
        const client = c.accept(fd, null, null);
        if (client < 0) {
            std.debug.print("[bridge] accept error\n", .{});
            sleepNs(std.time.ns_per_s);
            continue;
        }
        std.debug.print("[bridge] client connected\n", .{});

        const thread = std.Thread.spawn(.{}, handleTcpConnection, .{ client, &state }) catch |err| {
            std.debug.print("[bridge] failed to spawn handler: {}\n", .{err});
            _ = c.close(client);
            continue;
        };
        thread.detach();
    }
}

// ---- HTTP mode (-s flag ou --http) ----
//
// CORS habilitado (Access-Control-Allow-Origin: *) para que a GUI (host
// diferente quando roda em WSL/Windows ou como processo separado) possa
// conectar sem preflight. Em execucao local pura (127.0.0.1) nao seria
// estritamente necessario, mas o custo e zero.

fn sendHttpOk(fd: c_int, content_type: []const u8, body: []const u8) void {
    var buf: [4096]u8 = undefined;
    const resp = std.fmt.bufPrint(&buf,
        "HTTP/1.1 200 OK\r\nContent-Length: {d}\r\nContent-Type: {s}\r\nAccess-Control-Allow-Origin: *\r\n\r\n{s}",
        .{ body.len, content_type, body },
    ) catch return;
    _ = c.write(fd, resp.ptr, resp.len);
}

fn sendHttpNoContent(fd: c_int) void {
    _ = c.write(fd, "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nAccess-Control-Allow-Origin: *\r\n\r\n", 67);
}

/// Timestamp em milissegundos desde epoch (Unix). Usado no payload SSE.
fn nowMillis() i64 {
    var ts = Timespec{ .tv_sec = 0, .tv_nsec = 0 };
    _ = c.clock_gettime(c.CLOCK_REALTIME, @ptrCast(&ts));
    return @as(i64, ts.tv_sec) * 1000 + @divTrunc(@as(i64, ts.tv_nsec), std.time.ns_per_ms);
}

/// Escapa um buffer para JSON (control chars viram \uXXXX, aspas viram \").
/// O payload vai dentro de uma string JSON, entao so esses 2 precisam ser
/// escapados (alem dos controles). Buffer de saida deve ser >= buf.len*6.
fn jsonEscape(in: []const u8, out: []u8) ![]u8 {
    var n: usize = 0;
    for (in) |ch| {
        const needed: usize = if (ch < 0x20) 6 else 1;
        if (n + needed > out.len) return error.BufferTooSmall;
        switch (ch) {
            '"' => { out[n] = '\\'; out[n + 1] = '"'; n += 2; },
            '\\' => { out[n] = '\\'; out[n + 1] = '\\'; n += 2; },
            '\n' => { out[n] = '\\'; out[n + 1] = 'n'; n += 2; },
            '\r' => { out[n] = '\\'; out[n + 1] = 'r'; n += 2; },
            '\t' => { out[n] = '\\'; out[n + 1] = 't'; n += 2; },
            else => if (ch < 0x20) {
                const hex = "0123456789abcdef";
                out[n] = '\\';
                out[n + 1] = 'u';
                out[n + 2] = '0';
                out[n + 3] = '0';
                out[n + 4] = hex[(ch >> 4) & 0xf];
                out[n + 5] = hex[ch & 0xf];
                n += 6;
            } else {
                out[n] = ch;
                n += 1;
            },
        }
    }
    return out[0..n];
}

fn handleSse(fd: c_int, state: *SharedState) void {
    const header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n";
    _ = c.write(fd, header.ptr, header.len);

    var prev: [CODE_MAX]u8 = undefined;
    var prev_len: usize = 0;
    var esc_buf: [1536]u8 = undefined;
    var msg_buf: [2048]u8 = undefined;

    while (true) {
        if (state.readNew(&prev, &prev_len)) |data| {
            // Remove CR/LF final para o JSON ficar limpo.
            var code_slice: []const u8 = data;
            while (code_slice.len > 0 and (code_slice[code_slice.len - 1] == '\r' or code_slice[code_slice.len - 1] == '\n')) {
                code_slice = code_slice[0 .. code_slice.len - 1];
            }
            const escaped = jsonEscape(code_slice, &esc_buf) catch continue;
            const ts = nowMillis();
            const msg = std.fmt.bufPrint(&msg_buf, "data: {{\"code\":\"{s}\",\"ts\":{d}}}\n\n", .{ escaped, ts }) catch continue;
            if (c.write(fd, msg.ptr, msg.len) < 0) break;
        }
        sleepNs(50 * std.time.ns_per_ms);
    }
}

fn handleLatest(fd: c_int, state: *SharedState) void {
    var buf: [CODE_MAX]u8 = undefined;
    if (state.get(&buf)) |data| {
        sendHttpOk(fd, "text/plain", data);
    } else {
        sendHttpNoContent(fd);
    }
}

fn handleIndex(fd: c_int) void {
    sendHttpOk(fd, "text/html; charset=utf-8", index_html);
}

fn parseHttpPath(request: []const u8) ?[]const u8 {
    const line_end = std.mem.indexOfScalar(u8, request, '\r') orelse return null;
    const first_line = request[0..line_end];
    const method_end = std.mem.indexOfScalar(u8, first_line, ' ') orelse return null;
    const path_end = std.mem.indexOfScalarPos(u8, first_line, method_end + 1, ' ') orelse return null;
    return first_line[method_end + 1 .. path_end];
}

fn handleHttpConnection(fd: c_int, state: *SharedState) void {
    defer _ = c.close(fd);

    var buf: [8192]u8 = undefined;
    const n = c.read(fd, &buf, buf.len);
    if (n <= 0) return;

    const path = parseHttpPath(buf[0..@as(usize, @intCast(n))]) orelse return;

    if (std.mem.eql(u8, path, "/stream")) {
        handleSse(fd, state);
    } else if (std.mem.eql(u8, path, "/latest")) {
        handleLatest(fd, state);
    } else if (std.mem.eql(u8, path, "/health")) {
        sendHttpOk(fd, "text/plain", "OK");
    } else {
        handleIndex(fd);
    }
}

/// Loop de accept HTTP/SSE usando um SharedState já existente.
/// Usado tanto pelo modo HTTP standalone (runHttpMode) como pelo modo
/// híbrido (onde o estado é compartilhado com o lado TCP).
fn httpAcceptLoop(host: []const u8, port: u16, state: *SharedState) !void {
    var p: u16 = port;
    const fallback_end = if (port == HTTP_PORT_DEFAULT) HTTP_PORT_FALLBACK_END else port;
    var fd: c_int = -1;
    while (true) {
        fd = listenOn(host, p) catch |err| {
            if (err == error.BindFailed) {
                if (p == fallback_end) break;
                std.debug.print("[bridge] HTTP port {d} busy, trying {d}...\n", .{ p, p + 1 });
                p += 1;
                continue;
            }
            return err;
        };
        break;
    }
    if (fd < 0) {
        std.debug.print("[bridge] no free HTTP port in range {d}..{d}\n", .{ port, fallback_end });
        return error.BindFailed;
    }
    defer _ = c.close(fd);

    http_port_effective = p;
    std.debug.print("[bridge] starting HTTP server on {s}:{d}...\n", .{ host, p });

    while (true) {
        const client = c.accept(fd, null, null);
        if (client < 0) {
            std.debug.print("[bridge] accept error\n", .{});
            sleepNs(std.time.ns_per_s);
            continue;
        }
        const thread = std.Thread.spawn(.{}, handleHttpConnection, .{ client, state }) catch |err| {
            std.debug.print("[bridge] failed to spawn handler: {}\n", .{err});
            _ = c.close(client);
            continue;
        };
        thread.detach();
    }
}

/// Wrapper para std.Thread.spawn no modo híbrido.
fn httpAcceptLoopThread(port: u16, state: *SharedState) void {
    httpAcceptLoop("0.0.0.0", port, state) catch |err| {
        std.debug.print("[bridge] HTTP thread failed: {}\n", .{err});
    };
}

fn runHttpMode(host: []const u8, port: u16, fake_scan_ms: ?u64) !void {
    var state = SharedState{};
    try spawnSourceTasks(&state, fake_scan_ms);
    try httpAcceptLoop(host, port, &state);
}

// ---- CLI ----

pub fn main(init: std.process.Init) !u8 {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    defer init.arena.allocator().free(args);

    var serve_mode = false;
    var serve_addr: []const u8 = "http://0.0.0.0:9001";
    var tcp_port: u16 = TCP_PORT;
    var http_enabled = false;
    var http_port: u16 = HTTP_PORT_DEFAULT;
    var fake_scan_ms: ?u64 = null;
    var print_device_only = false;
    var print_http_port_only = false;
    const gpa = init.gpa;
    const io_inst = init.io;

    // Carrega arquivo de config antes do parse da CLI (CLI tem precedencia).
    var conf = ConfOverride{};
    loadConfig(io_inst, gpa, &conf);
    if (conf.baud) |b| serial_baud = b;
    if (conf.tcp_port) |p| tcp_port = p;
    if (conf.device) |d| serial_device = d;

    // --print-device: detecta e imprime o device, depois sai.
    // Usado pelo install.sh antes de instalar o bridge em /usr/local/bin.
    if (args.len >= 2 and std.mem.eql(u8, args[1], "--print-device")) {
        const path = autoDetectSerial(io_inst, gpa);
        defer gpa.free(path);
        std.debug.print("{s}\n", .{path});
        return 0;
    }

    // --version / -v : imprime versao humana (single-line) e sai.
    if (args.len >= 2 and (std.mem.eql(u8, args[1], "--version") or std.mem.eql(u8, args[1], "-v"))) {
        std.debug.print("Xe. {s} bridge {s}\n", .{ BRIDGE_VERSION, BRIDGE_BUILD });
        return 0;
    }

    // --print-version: imprime versao machine-readable (MAJOR.MINOR.PATCH.build) e sai.
    if (args.len >= 2 and std.mem.eql(u8, args[1], "--print-version")) {
        std.debug.print("{s}\n", .{versionFull()});
        return 0;
    }

    // --print-arch: imprime arquitetura (x86_64-linux-musl) e sai.
    if (args.len >= 2 and std.mem.eql(u8, args[1], "--print-arch")) {
        std.debug.print("{s}\n", .{BRIDGE_ARCH});
        return 0;
    }

    // --version-json: imprime JSON com version, build e arch. Para automacao.
    if (args.len >= 2 and std.mem.eql(u8, args[1], "--version-json")) {
        std.debug.print(
            \\{{"version":"{s}","bridge_build":"{s}","arch":"{s}"}}
        , .{ BRIDGE_VERSION, BRIDGE_BUILD, BRIDGE_ARCH });
        std.debug.print("\n", .{});
        return 0;
    }

    // --print-http-port: imprime a porta HTTP efetiva (9001 ou fallback).
    // Usado pela GUI para descobrir a porta do SSE sem hardcode.
    // Precisa rodar com --http (ou -s) ja bindado; em geral a GUI consulta
    // a porta padrao primeiro e so cai neste comando se 9001 falhar.
    if (args.len >= 2 and std.mem.eql(u8, args[1], "--print-http-port")) {
        print_http_port_only = true;
    }

    var i: usize = 1;
    while (i < args.len) : (i += 1) {
        const arg = args[i];
        if (std.mem.eql(u8, arg, "-h") or std.mem.eql(u8, arg, "--help")) {
            usage();
            return 0;
        }
        if (std.mem.eql(u8, arg, "--print-device")) {
            print_device_only = true;
            continue;
        }
        if (std.mem.eql(u8, arg, "--print-http-port")) {
            print_http_port_only = true;
            continue;
        }
        if (std.mem.eql(u8, arg, "--fake-scan")) {
            if (i + 1 >= args.len) {
                std.debug.print("[bridge] --fake-scan requires an interval in ms\n", .{});
                usage();
                return 1;
            }
            i += 1;
            fake_scan_ms = std.fmt.parseInt(u64, args[i], 10) catch {
                std.debug.print("[bridge] invalid fake-scan interval '{s}'\n", .{args[i]});
                usage();
                return 1;
            };
            continue;
        }
        if (std.mem.eql(u8, arg, "--tcp-port")) {
            if (i + 1 >= args.len) {
                std.debug.print("[bridge] --tcp-port requires a port number\n", .{});
                usage();
                return 1;
            }
            i += 1;
            tcp_port = std.fmt.parseInt(u16, args[i], 10) catch {
                std.debug.print("[bridge] invalid port '{s}'\n", .{args[i]});
                usage();
                return 1;
            };
            continue;
        }
        if (std.mem.eql(u8, arg, "--http")) {
            http_enabled = true;
            continue;
        }
        if (std.mem.eql(u8, arg, "--http-port")) {
            if (i + 1 >= args.len) {
                std.debug.print("[bridge] --http-port requires a port number\n", .{});
                usage();
                return 1;
            }
            i += 1;
            http_port = std.fmt.parseInt(u16, args[i], 10) catch {
                std.debug.print("[bridge] invalid http port '{s}'\n", .{args[i]});
                usage();
                return 1;
            };
            continue;
        }
        if (std.mem.eql(u8, arg, "--device")) {
            if (i + 1 >= args.len) {
                std.debug.print("[bridge] --device requires a path\n", .{});
                usage();
                return 1;
            }
            i += 1;
            serial_device = args[i];
            continue;
        }
        if (std.mem.eql(u8, arg, "--baud")) {
            if (i + 1 >= args.len) {
                std.debug.print("[bridge] --baud requires a baud rate\n", .{});
                usage();
                return 1;
            }
            i += 1;
            serial_baud = std.fmt.parseInt(u32, args[i], 10) catch {
                std.debug.print("[bridge] invalid baud '{s}'\n", .{args[i]});
                usage();
                return 1;
            };
            continue;
        }
        if (std.mem.eql(u8, arg, "--verbose")) {
            verbose = true;
            continue;
        }
        if (std.mem.eql(u8, arg, "-s") or std.mem.eql(u8, arg, "--serve")) {
            serve_mode = true;
            if (i + 1 < args.len) {
                i += 1;
                serve_addr = args[i];
            }
            continue;
        }
        usage();
        return 1;
    }

    if (print_device_only) {
        const path = autoDetectSerial(io_inst, gpa);
        defer gpa.free(path);
        std.debug.print("{s}\n", .{path});
        return 0;
    }

    // Sem --device, autodetecta agora (se autodetect falhar, SERIAL_DEFAULT).
    // serial_device aponta para o buffer alocado por autoDetectSerial, que vive
    // ate o fim do processo (controlado pela variavel global). Em ReleaseSafe
    // o leak é silencioso; em Debug o path alocado vira um "intentional leak"
    // (comum em singletons globais).
    if (fake_scan_ms == null) {
        if (std.mem.eql(u8, serial_device, SERIAL_DEFAULT)) {
            serial_device = autoDetectSerial(io_inst, gpa);
            std.debug.print("[bridge] device: {s} (autodetect)\n", .{serial_device});
        } else {
            std.debug.print("[bridge] device: {s} (--device)\n", .{serial_device});
        }
    }

    if (serve_mode) {
        const addr_str = if (std.mem.startsWith(u8, serve_addr, "http://"))
            serve_addr[7..]
        else if (std.mem.startsWith(u8, serve_addr, "https://"))
            serve_addr[8..]
        else
            serve_addr;

        const colon = std.mem.indexOfScalar(u8, addr_str, ':') orelse {
            std.debug.print("[bridge] invalid address '{s}'; expected host:port\n", .{serve_addr});
            return 1;
        };
        const host = addr_str[0..colon];
        const port_str = addr_str[colon + 1 ..];
        const port = std.fmt.parseInt(u16, port_str, 10) catch {
            std.debug.print("[bridge] invalid port '{s}'\n", .{port_str});
            return 1;
        };

        // --serve (HTTP-only) sobe so o HTTP; --print-http-port nao se aplica
        // nesse modo (a porta so e conhecida depois de subir o servidor).
        runHttpMode(host, port, fake_scan_ms) catch {
            std.debug.print("[bridge] could not start HTTP server on '{s}'\n", .{host});
            return 1;
        };
    } else if (http_enabled) {
        // Modo híbrido: TCP + HTTP com UM único leitor serial compartilhado.
        // Chamar spawnSourceTasks duas vezes (ex: runHttpInThread + runTcpMode)
        // cria dois serialReaderTask competindo pelos bytes da serial, causando
        // scans perdidos ~50% do tempo.
        std.debug.print("[bridge] hybrid mode: TCP {d} + HTTP {d}\n", .{ tcp_port, http_port });
        var state = SharedState{};
        try spawnSourceTasks(&state, fake_scan_ms);

        const http_thread = std.Thread.spawn(.{}, httpAcceptLoopThread, .{ http_port, &state }) catch |err| {
            std.debug.print("[bridge] failed to start HTTP thread: {}\n", .{err});
            return 1;
        };
        http_thread.detach();
        // Pequeno delay para o HTTP bindar antes da GUI conectar.
        sleepNs(100 * std.time.ns_per_ms);
        if (print_http_port_only) {
            std.debug.print("{d}\n", .{http_port_effective});
            return 0;
        }
        const tcp_fd = try listenOn("0.0.0.0", tcp_port);
        defer _ = c.close(tcp_fd);
        std.debug.print("[bridge] starting TCP server on 0.0.0.0:{d}...\n", .{tcp_port});
        while (true) {
            const client = c.accept(tcp_fd, null, null);
            if (client < 0) {
                std.debug.print("[bridge] accept error\n", .{});
                sleepNs(std.time.ns_per_s);
                continue;
            }
            std.debug.print("[bridge] client connected\n", .{});
            const thread = std.Thread.spawn(.{}, handleTcpConnection, .{ client, &state }) catch |err| {
                std.debug.print("[bridge] failed to spawn handler: {}\n", .{err});
                _ = c.close(client);
                continue;
            };
            thread.detach();
        }
    } else {
        if (print_http_port_only) {
            // Sem HTTP habilitado, reporta a porta padrao (nao subiu servidor).
            std.debug.print("{d}\n", .{http_port_effective});
            return 0;
        }
        try runTcpMode(tcp_port, fake_scan_ms);
    }

    return 0;
}


// ---- Tests ----

test "SharedState: update and get" {
    var state = SharedState{};
    const data = "1234567890";
    state.update(data);

    var buf: [256]u8 = undefined;
    const result = state.get(&buf);
    try testing.expect(result != null);
    try testing.expectEqualStrings(data, result.?);
}

test "SharedState: readNew detects changes" {
    var state = SharedState{};
    var prev: [256]u8 = undefined;
    var prev_len: usize = 0;

    state.update("first");
    const r1 = state.readNew(&prev, &prev_len);
    try testing.expect(r1 != null);
    try testing.expectEqualStrings("first", r1.?);

    const r2 = state.readNew(&prev, &prev_len);
    try testing.expect(r2 == null);

    state.update("second");
    const r3 = state.readNew(&prev, &prev_len);
    try testing.expect(r3 != null);
    try testing.expectEqualStrings("second", r3.?);
}

test "SharedState: readNew after same data returns null" {
    var state = SharedState{};
    state.update("abc");
    var prev: [256]u8 = undefined;
    var prev_len: usize = 0;
    _ = state.readNew(&prev, &prev_len);
    state.update("abc");
    const r = state.readNew(&prev, &prev_len);
    try testing.expect(r == null);
}

test "SharedState: empty state get returns null" {
    var state = SharedState{};
    var buf: [256]u8 = undefined;
    const r = state.get(&buf);
    try testing.expect(r == null);
}

test "SharedState: update overwrites old data" {
    var state = SharedState{};
    state.update("old");
    state.update("new");
    var buf: [256]u8 = undefined;
    const r = state.get(&buf);
    try testing.expectEqualStrings("new", r.?);
}

test "SharedState: readSince starts from current seq" {
    var state = SharedState{};
    state.update("before-connect");
    var last_seq: u64 = state.currentSeq();

    var buf: [256]u8 = undefined;
    try testing.expect(state.readSince(&buf, &last_seq) == null);

    state.update("after-connect");
    const r = state.readSince(&buf, &last_seq);
    try testing.expect(r != null);
    try testing.expectEqualStrings("after-connect", r.?);
}

test "SharedState: readSince delivers identical repeated data" {
    var state = SharedState{};
    var last_seq: u64 = state.currentSeq();

    var buf: [256]u8 = undefined;
    state.update("1111");
    try testing.expectEqualStrings("1111", state.readSince(&buf, &last_seq).?);

    state.update("1111");
    const r = state.readSince(&buf, &last_seq);
    try testing.expect(r != null);
    try testing.expectEqualStrings("1111", r.?);
}

test "SharedState: readSince with empty state returns null" {
    var state = SharedState{};
    var last_seq: u64 = state.currentSeq();
    var buf: [256]u8 = undefined;
    try testing.expect(state.readSince(&buf, &last_seq) == null);
}

test "parseHttpPath: simple GET" {
    const req = "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n";
    const path = parseHttpPath(req);
    try testing.expectEqualStrings("/", path.?);
}

test "parseHttpPath: with path" {
    const req = "GET /stream HTTP/1.1\r\n\r\n";
    const path = parseHttpPath(req);
    try testing.expectEqualStrings("/stream", path.?);
}

test "parseHttpPath: with query string" {
    const req = "GET /latest?ts=123 HTTP/1.1\r\n\r\n";
    const path = parseHttpPath(req);
    try testing.expectEqualStrings("/latest?ts=123", path.?);
}

test "parseHttpPath: invalid request" {
    try testing.expect(parseHttpPath("not-http") == null);
    try testing.expect(parseHttpPath("") == null);
}

test "parseHttpPath: POST request" {
    const req = "POST /data HTTP/1.1\r\nContent-Length: 0\r\n\r\n";
    const path = parseHttpPath(req);
    try testing.expectEqualStrings("/data", path.?);
}
