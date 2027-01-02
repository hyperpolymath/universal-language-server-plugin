// SPDX-License-Identifier: MPL-2.0
// Copyright (c) Jonathan D.A. Jewell <j.d.a.jewell@open.ac.uk>
// universal-language-server-plugin FFI build configuration.
//
// Modernised from the partly rendered RSR scaffold (which still carried
// {{project}} placeholders and a pre-0.13 build API) so that
// `zig build`, `zig build test` and `zig build test-integration`
// actually compile and run. Verified with Zig 0.17.1.

const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});

    const lib_module = b.createModule(.{
        .root_source_file = b.path("src/main.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });

    const lib = b.addLibrary(.{
        .name = "universal_language_server_plugin",
        .linkage = .dynamic,
        .version = .{ .major = 0, .minor = 1, .patch = 0 },
        .root_module = lib_module,
    });
    b.installArtifact(lib);

    const lib_static = b.addLibrary(.{
        .name = "universal_language_server_plugin",
        .linkage = .static,
        .root_module = lib_module,
    });
    b.installArtifact(lib_static);

    // C header for consumers of the FFI.
    const header = b.addInstallHeaderFile(
        b.path("include/universal_language_server_plugin.h"),
        "universal_language_server_plugin.h",
    );
    b.getInstallStep().dependOn(&header.step);

    // Unit tests embedded in src/main.zig.
    const lib_tests = b.addTest(.{ .root_module = lib_module });
    const run_lib_tests = b.addRunArtifact(lib_tests);
    const test_step = b.step("test", "Run library unit tests");
    test_step.dependOn(&run_lib_tests.step);

    // Integration tests exercise the exported C ABI from outside.
    const integration_module = b.createModule(.{
        .root_source_file = b.path("test/integration_test.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    const integration_tests = b.addTest(.{ .root_module = integration_module });
    integration_tests.root_module.linkLibrary(lib);
    const run_integration_tests = b.addRunArtifact(integration_tests);
    const integration_test_step = b.step("test-integration", "Run FFI integration tests");
    integration_test_step.dependOn(&run_integration_tests.step);
}
