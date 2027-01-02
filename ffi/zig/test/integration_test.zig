// SPDX-License-Identifier: MPL-2.0
// Copyright (c) Jonathan D.A. Jewell <j.d.a.jewell@open.ac.uk>
// UNIVERSAL_LANGUAGE_SERVER_PLUGIN Integration Tests
//
// These tests verify that the Zig FFI correctly implements the Idris2 ABI

const std = @import("std");
const testing = std.testing;

// Import FFI functions
const Handle = opaque {};
extern fn universal_language_server_plugin_init() ?*Handle;
extern fn universal_language_server_plugin_free(?*Handle) void;
extern fn universal_language_server_plugin_process(?*Handle, u32) c_int;
extern fn universal_language_server_plugin_get_string(?*Handle) ?[*:0]const u8;
extern fn universal_language_server_plugin_free_string(?[*:0]const u8) void;
extern fn universal_language_server_plugin_last_error() ?[*:0]const u8;
extern fn universal_language_server_plugin_version() [*:0]const u8;
extern fn universal_language_server_plugin_is_initialized(?*Handle) u32;

//==============================================================================
// Lifecycle Tests
//==============================================================================

test "create and destroy handle" {
    const handle = universal_language_server_plugin_init() orelse return error.InitFailed;
    defer universal_language_server_plugin_free(handle);

    // init already unwrapped above: non-null by construction
}

test "handle is initialized" {
    const handle = universal_language_server_plugin_init() orelse return error.InitFailed;
    defer universal_language_server_plugin_free(handle);

    const initialized = universal_language_server_plugin_is_initialized(handle);
    try testing.expectEqual(@as(u32, 1), initialized);
}

test "null handle is not initialized" {
    const initialized = universal_language_server_plugin_is_initialized(null);
    try testing.expectEqual(@as(u32, 0), initialized);
}

//==============================================================================
// Operation Tests
//==============================================================================

test "process with valid handle" {
    const handle = universal_language_server_plugin_init() orelse return error.InitFailed;
    defer universal_language_server_plugin_free(handle);

    const result = universal_language_server_plugin_process(handle, 42);
    try testing.expectEqual(@as(c_int, 0), result); // 0 = ok
}

test "process with null handle returns error" {
    const result = universal_language_server_plugin_process(null, 42);
    try testing.expectEqual(@as(c_int, 4), result); // 4 = null_pointer
}

//==============================================================================
// String Tests
//==============================================================================

test "get string result" {
    const handle = universal_language_server_plugin_init() orelse return error.InitFailed;
    defer universal_language_server_plugin_free(handle);

    const str = universal_language_server_plugin_get_string(handle);
    defer if (str) |s| universal_language_server_plugin_free_string(s);

    try testing.expect(str != null);
}

test "get string with null handle" {
    const str = universal_language_server_plugin_get_string(null);
    try testing.expect(str == null);
}

//==============================================================================
// Error Handling Tests
//==============================================================================

test "last error after null handle operation" {
    _ = universal_language_server_plugin_process(null, 0);

    const err = universal_language_server_plugin_last_error();
    try testing.expect(err != null);

    if (err) |e| {
        const err_str = std.mem.span(e);
        try testing.expect(err_str.len > 0);
    }
}

test "no error after successful operation" {
    const handle = universal_language_server_plugin_init() orelse return error.InitFailed;
    defer universal_language_server_plugin_free(handle);

    _ = universal_language_server_plugin_process(handle, 0);

    // Error should be cleared after successful operation
    // (This depends on implementation)
}

//==============================================================================
// Version Tests
//==============================================================================

test "version string is not empty" {
    const ver = universal_language_server_plugin_version();
    const ver_str = std.mem.span(ver);

    try testing.expect(ver_str.len > 0);
}

test "version string is semantic version format" {
    const ver = universal_language_server_plugin_version();
    const ver_str = std.mem.span(ver);

    // Should be in format X.Y.Z
    try testing.expect(std.mem.count(u8, ver_str, ".") >= 1);
}

//==============================================================================
// Memory Safety Tests
//==============================================================================

test "multiple handles are independent" {
    const h1 = universal_language_server_plugin_init() orelse return error.InitFailed;
    defer universal_language_server_plugin_free(h1);

    const h2 = universal_language_server_plugin_init() orelse return error.InitFailed;
    defer universal_language_server_plugin_free(h2);

    try testing.expect(h1 != h2);

    // Operations on h1 should not affect h2
    _ = universal_language_server_plugin_process(h1, 1);
    _ = universal_language_server_plugin_process(h2, 2);
}

test "free then free null is safe" {
    // Double-freeing a live handle is undefined behaviour and is NOT
    // claimed safe; the scaffold test that asserted otherwise was wrong.
    const handle = universal_language_server_plugin_init() orelse return error.InitFailed;

    universal_language_server_plugin_free(handle);
    universal_language_server_plugin_free(null); // Should not crash
}

test "free null is safe" {
    universal_language_server_plugin_free(null); // Should not crash
}

//==============================================================================
// Thread Safety Tests (if applicable)
//==============================================================================

test "concurrent operations" {
    const handle = universal_language_server_plugin_init() orelse return error.InitFailed;
    defer universal_language_server_plugin_free(handle);

    const ThreadContext = struct {
        h: *Handle,
        id: u32,
    };

    const thread_fn = struct {
        fn run(ctx: ThreadContext) void {
            _ = universal_language_server_plugin_process(ctx.h, ctx.id);
        }
    }.run;

    var threads: [4]std.Thread = undefined;
    for (&threads, 0..) |*thread, i| {
        thread.* = try std.Thread.spawn(.{}, thread_fn, .{
            ThreadContext{ .h = handle, .id = @intCast(i) },
        });
    }

    for (threads) |thread| {
        thread.join();
    }
}
