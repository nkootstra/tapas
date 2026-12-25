use tapas::filters::{EvidenceClass, StreamFilterOutput, build};
mod common;
use common::fixture;

type BuildCase<'a> = (&'a [&'a [u8]], Vec<u8>, i32, &'a [u8]);

#[test]
fn cargo_build_fixture_matches_the_pinned_wrapper_oracle() {
    let input = fixture("cargo_build.txt");
    let expected = concat!(
        "warning: unused variable: `tmp`\n",
        " --> src/lib.rs:42:9\n",
        "   |\n",
        "42 |     let tmp = 5;\n",
        "   |         ^^^ help: if this is intentional, prefix it with an underscore: `_tmp`\n",
        "   |\n",
        "   = note: `#[warn(unused_variables)]` on by default\n",
        "\n",
        "cargo: Finished dev; 7 crates\n",
    );

    assert_eq!(
        build::dispatch_streams_argv(&[b"cargo", b"build"], &input, b"", 0, false).unwrap(),
        StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );
}

#[test]
fn make_ninja_go_and_zig_builds_match_the_pinned_wrapper_oracles() {
    let cases: &[BuildCase<'_>] = &[
        (
            &[b"make"],
            fixture("make_build.txt"),
            0,
            concat!(
                "src/baz.c:18:12: warning: unused variable 'tmp' [-Wunused-variable]\n",
                "Compiled 5 (make)\n",
            )
            .as_bytes(),
        ),
        (
            &[b"ninja"],
            fixture("ninja_build.txt"),
            0,
            concat!(
                "main.c:1:22: warning: unused variable 'unused' [-Wunused-variable]\n",
                "1 warning generated.\n",
                "built 2 (ninja)\n",
            )
            .as_bytes(),
        ),
        (
            &[b"go", b"build", b"./..."],
            fixture("go_build.txt"),
            1,
            concat!(
                "internal/auth/token.go:42:9: declared and not used: claims\n",
                "Compiled 6 (go)\n",
            )
            .as_bytes(),
        ),
        (
            &[b"zig", b"build"],
            b"info: compiling app\nerror: expected type bool\n".to_vec(),
            1,
            b"info: compiling app\nerror: expected type bool\n",
        ),
    ];

    for (argv, input, exit_code, expected) in cases {
        assert_eq!(
            build::dispatch_streams_argv(argv, input, b"", *exit_code, false).unwrap(),
            StreamFilterOutput::new(
                expected.to_vec(),
                Vec::new(),
                if *exit_code == 0 {
                    EvidenceClass::PotentiallyLossy
                } else {
                    EvidenceClass::FactComplete
                },
            ),
            "argv {argv:?}",
        );
    }
}

#[test]
fn native_builds_preserve_facts_beside_zig_summaries() {
    let cases = [
        (
            &[b"make".as_slice()][..],
            b"Build Summary: 1/1 steps succeeded\nerror: packaging failed after sub-build\n"
                .as_slice(),
            2,
        ),
        (
            &[b"zig".as_slice(), b"build".as_slice()][..],
            b"warning: deprecated build option\nBuild Summary: 1/1 steps succeeded\n".as_slice(),
            0,
        ),
    ];

    for (argv, input, exit_code) in &cases {
        assert_eq!(
            build::dispatch_streams_argv(argv, input, b"", *exit_code, false).unwrap(),
            StreamFilterOutput::new(
                input.to_vec(),
                Vec::new(),
                if *exit_code == 0 {
                    EvidenceClass::PotentiallyLossy
                } else {
                    EvidenceClass::FactComplete
                },
            ),
            "argv {argv:?}",
        );
    }
}

#[test]
fn ninja_preserves_overflowing_progress_counters() {
    let input = b"[9999999999999999999999999999999999999999/1] cc file.c\n";

    assert_eq!(
        build::dispatch_streams_argv(&[b"ninja"], input, b"", 0, false).unwrap(),
        StreamFilterOutput::new(input.to_vec(), Vec::new(), EvidenceClass::ByteExact,),
    );
}

#[test]
fn npm_build_fixture_matches_the_pinned_bundler_oracle() {
    let input = fixture("vite_build.txt");
    let expected = concat!(
        "vite v5.4.2 building for production...\n",
        "✓ 1248 modules transformed.\n",
        "\n",
        "(!) Some chunks are larger than 500 kB after minification. Consider:\n",
        "- Using dynamic import() to code-split the application\n",
        "- Use build.rollupOptions.output.manualChunks to improve chunking\n",
        "- Adjust chunk size limit for this warning via build.chunkSizeWarningLimit\n",
        "\n",
        "✓ built in 12.34s\n",
        "\n",
        "assets x10; largest:\n",
        "- dist/assets/index-Bj4i90KS.js 485.20 kB │ gzip: 148.71 kB\n",
        "- dist/assets/vendor-chart-Lk2P0nMz.js 321.10 kB │ gzip: 98.42 kB\n",
        "- dist/assets/vendor-react-Qf8X1pPw.js 142.65 kB │ gzip: 45.23 kB\n",
        "- dist/assets/index-Bj4i90KS.css 18.42 kB │ gzip: 4.10 kB\n",
        "- dist/assets/dashboard-Mf3K2sxR.js 12.18 kB │ gzip: 4.43 kB\n",
    );

    assert_eq!(
        build::dispatch_streams_argv(&[b"npm", b"run", b"build"], &input, b"", 0, false).unwrap(),
        StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );
}

#[test]
fn web_builds_keep_warnings_of_node_that_are_not_about_deprecation() {
    let build_log = "vite v7.1.2 building for production...\n\
        (node:42) [DEP0040] DeprecationWarning: The `punycode` module is deprecated.\n\
        (Use `node --trace-deprecation ...` to show where the warning was created)\n\
        (node:42) MaxListenersExceededWarning: Possible EventEmitter memory leak detected.\n\
        \u{2713} built in 512ms\n";
    let output =
        build::dispatch_streams_argv(&[b"vite", b"build"], build_log.as_bytes(), b"", 0, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "vite v7.1.2 building for production...\n\
         (node:42) MaxListenersExceededWarning: Possible EventEmitter memory leak detected.\n\
         \u{2713} built in 512ms\n\n"
    );
}

#[test]
fn a_failed_make_shows_the_command_that_ran_last() {
    let output = build::dispatch_streams_argv(
        &[b"make"],
        b"cc -c -O2 a.c -o a.o\ncc -c -DOLD b.c -o b.o\n",
        b"b.c:3:5: error: expected ';'\nmake: *** [b.o] Error 1\n",
        2,
        false,
    )
    .unwrap();
    let shown = [output.stdout, output.stderr].concat();
    let shown = String::from_utf8(shown).unwrap();
    assert!(shown.contains("cc -c -DOLD b.c -o b.o\n"), "{shown}");
}

#[test]
fn next_webpack_and_turbo_outputs_match_the_pinned_oracles() {
    let next = fixture("next_build.txt");
    let next_expected = concat!(
        "  ▲ Next.js 14.2.5\n",
        "  - Environments: .env.local, .env\n",
        "\n",
        " ✓ Compiled successfully\n",
        "   Linting and checking validity of types ...\n",
        "\n",
        "./app/dashboard/page.tsx\n",
        "12:8  Warning: 'useEffect' is defined but never used.  @typescript-eslint/no-unused-vars\n",
        "\n",
        "./app/settings/page.tsx\n",
        "27:14  Warning: React Hook useEffect has a missing dependency: 'userId'.  react-hooks/exhaustive-deps\n",
        "\n",
        " ✓ Collecting page data\n",
        " ✓ Generating static pages (8/8)\n",
        " ✓ Collecting build traces\n",
        " ✓ Finalizing page optimization\n",
        "\n",
        "Route (app)                              Size     First Load JS\n",
        "┌ ○ /                                    1.84 kB         92.4 kB\n",
        "├ ○ /_not-found                          885 B          85.4 kB\n",
        "├ ○ /about                               142 B          84.7 kB\n",
        "├ ○ /dashboard                           4.21 kB         118 kB\n",
        "├ ○ /login                               2.34 kB         97.1 kB\n",
        "├ ○ /settings                            3.18 kB         115 kB\n",
        "├ λ /api/auth/[...nextauth]              0 B                0 B\n",
        "└ λ /api/foo                             0 B                0 B\n",
        "+ First Load JS shared by all            84.6 kB\n",
        "  ├ chunks/472-9af3d2.js                 29 kB\n",
        "  ├ chunks/fd9d1056-bc8e2a.js            53.5 kB\n",
        "  └ other shared chunks (total)          1.92 kB\n",
        "\n",
        "○  (Static)   prerendered as static content\n",
        "λ  (Dynamic)  server-rendered on demand\n",
        "\n",
    );
    assert_eq!(
        build::dispatch_streams_argv(&[b"next", b"build"], &next, b"", 0, false).unwrap(),
        StreamFilterOutput::new(
            next_expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );

    let webpack = fixture("webpack_build.txt");
    let webpack_expected = concat!(
        "webpack 5.107.2 compiled successfully in 124 ms\n",
        "\n",
        "asset bundle.js 49 bytes [emitted] [minimized] (name: main)\n",
    );
    assert_eq!(
        build::dispatch_streams_argv(&[b"webpack"], &webpack, b"", 0, false).unwrap(),
        StreamFilterOutput::new(
            webpack_expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );

    let turbo = fixture("turbo_error.txt");
    assert_eq!(
        build::dispatch_streams_argv(&[b"turbo", b"build"], &turbo, b"", 1, false).unwrap(),
        StreamFilterOutput::new(
            b"> myapp:lint\n\nError: src/index.ts(5,1): error TS2304\n\nTasks:    0 successful, 1 total\n\n".to_vec(),
            Vec::new(),
            EvidenceClass::FactComplete,
        ),
    );
}

#[test]
fn webpack_preserves_assets_with_overflowing_sizes() {
    let input = concat!(
        "asset bundle.js 9999999999999999999999999999999999999999 bytes\n",
        "webpack 5 compiled successfully\n",
    );

    assert_eq!(
        build::dispatch_streams_argv(&[b"webpack"], input.as_bytes(), b"", 0, false).unwrap(),
        StreamFilterOutput::new(
            format!("{input}\n").into_bytes(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );
}

#[test]
fn dotnet_build_test_format_and_restore_match_the_pinned_oracles() {
    let cases: &[BuildCase<'_>] = &[
        (
            &[b"dotnet", b"build"],
            fixture("dotnet_build_failed.txt"),
            1,
            concat!(
                "src/Program.cs(10,5): error CS1002: ; expected [/home/user/MyApp/MyApp.csproj]\n",
                "Build FAILED.\n",
                "    0 Warning(s)\n",
                "    1 Error(s)\n",
            )
            .as_bytes(),
        ),
        (
            &[b"dotnet", b"build"],
            concat!(
                "  Restored /r/src/Lib/Lib.csproj (in 26 ms).\n",
                "/r/src/Lib/A.cs(2,37): warning CA1819: Use a list (https://learn.microsoft.com/dotnet/quality-rules/ca1819) [/r/src/Lib/Lib.csproj::TargetFramework=net9.0]\n",
                "/r/src/Lib/A.cs(2,98): warning CS8625: Cannot be null. [/r/src/Lib/Lib.csproj]\n",
                "/r/shared/B.cs(1,1): warning X1: See (https://example.com/x1) [/r/src/Lib/Lib.csproj]\n",
                "Build succeeded.\n",
                "/r/src/Lib/A.cs(2,98): warning CS8625: Cannot be null. [/r/src/Lib/Lib.csproj]\n",
            )
            .into(),
            1,
            concat!(
                "/r/src/Lib/A.cs(2,37): warning CA1819: Use a list [net9.0]\n",
                "/r/src/Lib/A.cs(2,98): warning CS8625: Cannot be null.\n",
                "/r/shared/B.cs(1,1): warning X1: See (https://example.com/x1) [/r/src/Lib/Lib.csproj]\n",
                "Build succeeded.\n",
            )
            .as_bytes(),
        ),
        (
            &[b"dotnet", b"test"],
            fixture("dotnet_test_failed.txt"),
            1,
            concat!(
                "  Failed MyApp.Tests.CalculatorTests.Subtract [4 ms]\n",
                "  Error Message:\n",
                "   Assert.Equal() Failure: Values differ\n",
                "Expected: 2\n",
                "Actual:   3\n",
                "  Stack Trace:\n",
                "     at MyApp.Tests.CalculatorTests.Subtract() in /home/user/MyApp/tests/CalculatorTests.cs:line 8\n",
                "Failed!  - Failed:     1, Passed:     0, Skipped:     0, Total:     1, Duration: 13 ms - MyApp.dll (net8.0)\n",
            )
            .as_bytes(),
        ),
        (
            &[b"dotnet", b"format"],
            b"Formatting code files in workspace\nWarnings were encountered while loading the workspace.\n".to_vec(),
            0,
            b"Warnings were encountered while loading the workspace.\n",
        ),
        (
            &[b"dotnet", b"restore"],
            b"Determining projects to restore...\nRestored app.csproj (in 1.2 sec).\n".to_vec(),
            0,
            b"Restored app.csproj (in 1.2 sec).\n",
        ),
    ];

    for (argv, input, exit_code, expected) in cases {
        assert_eq!(
            build::dispatch_streams_argv(argv, input, b"", *exit_code, false).unwrap(),
            StreamFilterOutput::new(
                expected.to_vec(),
                Vec::new(),
                if *exit_code == 0 {
                    EvidenceClass::PotentiallyLossy
                } else {
                    EvidenceClass::FactComplete
                },
            ),
            "argv {argv:?}",
        );
    }
}

#[test]
fn dotnet_build_and_format_require_recognizable_output() {
    for argv in [
        &[b"dotnet".as_slice(), b"build"][..],
        &[b"dotnet".as_slice(), b"format"][..],
    ] {
        let stdout = b"NAME       VALUE\nexample    arbitrary\n";
        let stderr = b"diagnostic descriptor\n";
        assert_eq!(
            build::dispatch_streams_argv(argv, stdout, stderr, 0, false).unwrap(),
            StreamFilterOutput::passthrough(stdout, stderr),
            "argv {argv:?}",
        );
    }

    let unknown = b"NAME       VALUE\nexample    arbitrary\n";
    for argv in [
        &[b"dotnet".as_slice(), b"build"][..],
        &[b"dotnet".as_slice(), b"format"][..],
    ] {
        assert_eq!(
            build::dispatch_streams_argv(argv, unknown, b"", 0, false).unwrap(),
            StreamFilterOutput::passthrough(unknown, b""),
            "argv {argv:?}",
        );
    }

    let recognized = b"Determining projects to restore...\n  demo -> /tmp/demo.dll\nBuild succeeded.\n    0 Warning(s)\n    0 Error(s)\n";
    let output =
        build::dispatch_streams_argv(&[b"dotnet", b"build"], recognized, b"", 0, false).unwrap();
    assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy);
    assert_eq!(
        output.stdout,
        b"Build succeeded.\n    0 Warning(s)\n    0 Error(s)\n"
    );
}

#[test]
fn prisma_migrate_bounded_human_routes_preserve_actionable_state() {
    let status = concat!(
        "Environment variables loaded from .env\n",
        "Prisma schema loaded from prisma/schema.prisma\n",
        "Datasource \"db\": PostgreSQL database \"app\"\n",
        "\n",
        "3 migrations found in prisma/migrations\n",
        "The following migration have not yet been applied:\n",
        "20260813090000_add_accounts\n",
        "To apply migrations in development run prisma migrate dev.\n",
    );
    let output = build::dispatch_streams_argv(
        &[b"prisma", b"migrate", b"status"],
        status.as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert_eq!(
        output.stdout,
        concat!(
            "Datasource \"db\": PostgreSQL database \"app\"\n\n",
            "3 migrations found in prisma/migrations\n",
            "The following migration have not yet been applied:\n",
            "20260813090000_add_accounts\n",
            "To apply migrations in development run prisma migrate dev.\n",
        )
        .as_bytes()
    );

    let failed = concat!(
        "Prisma schema loaded from prisma/schema.prisma\n",
        "Error: P3009\n",
        "migrate found failed migrations in the target database.\n",
        "The `20260813090000_add_accounts` migration failed at 2026-08-13.\n",
    );
    let output = build::dispatch_streams_argv(
        &[b"prisma", b"migrate", b"deploy"],
        b"",
        failed.as_bytes(),
        7,
        false,
    )
    .unwrap();
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        concat!(
            "Error: P3009\n",
            "migrate found failed migrations in the target database.\n",
            "The `20260813090000_add_accounts` migration failed at 2026-08-13.\n",
        )
        .as_bytes()
    );
    assert_eq!(output.evidence, EvidenceClass::FactComplete);

    let diff = b"[+] Added tables\n  - Account\n\n[*] Changed the `User` table\n  [+] Added column `email`\n";
    let output = build::dispatch_streams_argv(
        &[
            b"prisma",
            b"migrate",
            b"diff",
            b"--from-empty",
            b"--to-schema",
            b"schema.prisma",
        ],
        diff,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, diff);
    assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy);

    let resolved = b"Migration 20260813090000_add_accounts marked as applied.\n";
    let output = build::dispatch_streams_argv(
        &[
            b"prisma",
            b"migrate",
            b"resolve",
            b"--applied",
            b"20260813090000_add_accounts",
        ],
        resolved,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, resolved);
}

#[test]
fn prisma_machine_malformed_and_unbounded_routes_are_byte_exact() {
    let stdout = b"CREATE TABLE account (id integer);\n";
    let stderr = b"descriptor\n";
    for argv in [
        &[b"prisma".as_slice(), b"migrate", b"diff", b"--script"][..],
        &[
            b"prisma".as_slice(),
            b"migrate",
            b"diff",
            b"--output",
            b"diff.sql",
        ][..],
        &[b"prisma".as_slice(), b"migrate", b"dev"][..],
        &[b"prisma".as_slice(), b"migrate", b"status", b"--bogus"][..],
        &[b"prisma".as_slice(), b"migrate", b"deploy", b"--", b"extra"][..],
        &[b"prisma".as_slice(), b"migrate", b"diff", b"--from-empty"][..],
        &[
            b"prisma".as_slice(),
            b"migrate",
            b"resolve",
            b"--applied",
            b"one",
            b"--rolled-back",
            b"two",
        ][..],
    ] {
        assert_eq!(
            build::dispatch_streams_argv(argv, stdout, stderr, 0, false).unwrap(),
            StreamFilterOutput::passthrough(stdout, stderr),
            "argv {argv:?}",
        );
    }

    let non_utf8 = b"Error: P3009\n\xffstate\n";
    assert_eq!(
        build::dispatch_streams_argv(&[b"prisma", b"migrate", b"status"], non_utf8, b"", 1, false,)
            .unwrap(),
        StreamFilterOutput::passthrough(non_utf8, b""),
    );
}

#[test]
fn rake_only_compacts_recognizable_metadata_routes() {
    for argv in [
        &[b"rake".as_slice(), b"-T"][..],
        &[b"rake".as_slice(), b"--tasks"][..],
        &[b"rake".as_slice(), b"-D", b"db:migrate"][..],
        &[b"rake".as_slice(), b"--describe", b"db:migrate"][..],
        &[b"rake".as_slice(), b"-P"][..],
        &[b"rake".as_slice(), b"--prereqs"][..],
        &[b"rake".as_slice(), b"-W", b"db:migrate"][..],
        &[b"rake".as_slice(), b"--where", b"db:migrate"][..],
    ] {
        let stdout = b"rake db:migrate  # Migrate the database without losing this descriptor\n";
        let output = build::dispatch_streams_argv(argv, stdout, b"", 0, false).unwrap();
        assert_eq!(output.stdout, stdout, "argv {argv:?}");
        assert_eq!(
            output.evidence,
            EvidenceClass::PotentiallyLossy,
            "argv {argv:?}"
        );
    }

    let described =
        b"rake db:migrate\n    Migrate the database\n    across every configured shard\n";
    let output = build::dispatch_streams_argv(
        &[b"rake", b"--describe", b"db:migrate"],
        described,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, described);
}

#[test]
fn rake_tasks_machine_and_malformed_output_are_route_owned_passthrough() {
    let cases: &[(&[&[u8]], &[u8])] = &[
        (&[b"rake", b"db:report"], b"name,total\nexample,42\n"),
        (
            &[b"rake", b"db:report"],
            b"{\"name\":\"example\",\"total\":42}\n",
        ),
        (
            &[b"rake", b"-T", b"--", b"unexpected"],
            b"rake db:migrate # migrate\n",
        ),
        (&[b"rake", b"-T"], b"arbitrary table\nvalue 42\n"),
        (&[b"rake", b"-T"], b"rake task # descriptor\n\xff"),
    ];
    for &(argv, stdout) in cases {
        let stderr = b"descriptor on stderr\n";
        assert_eq!(
            build::dispatch_streams_argv(argv, stdout, stderr, 0, false).unwrap(),
            StreamFilterOutput::passthrough(stdout, stderr),
            "argv {argv:?}",
        );
    }
}

#[test]
fn gradle_wrappers_match_the_pinned_failure_oracles() {
    let gradle_cases: &[(&[&[u8]], &str, &str)] = &[
        (
            &[b"gradle", b"build"],
            "gradle_build_failed.txt",
            concat!(
                "> Task :app:compileDebugKotlin FAILED\n",
                "FAILURE: Build failed with an exception.\n",
                "* What went wrong:\n",
                "Execution failed for task ':app:compileDebugKotlin'.\n",
                "> Compilation error. See log for more details\n",
                "e: /home/user/MyApp/app/src/main/java/com/example/myapp/MainActivity.kt: (42, 5): Unresolved reference: MyService\n",
                "e: /home/user/MyApp/app/src/main/java/com/example/myapp/MainActivity.kt: (56, 17): Type mismatch: inferred type is String but Int was expected\n",
                "BUILD FAILED in 12s\n",
                "2 actionable tasks: 2 executed\n",
            ),
        ),
        (
            &[b"gradlew", b"test"],
            "gradle_test_failed.txt",
            concat!(
                "> Task :app:testDebugUnitTest\n",
                "com.example.myapp.CalculatorTest > testSubtraction FAILED\n",
                "    java.lang.AssertionError: expected:<3> but was:<-1>\n",
                "        at org.junit.Assert.fail(Assert.java:89)\n",
                "        at org.junit.Assert.assertEquals(Assert.java:197)\n",
                "        at com.example.myapp.CalculatorTest.testSubtraction(CalculatorTest.kt:25)\n",
                "com.example.myapp.MainViewModelTest > loadDataError FAILED\n",
                "    kotlin.NotImplementedError: An operation is not implemented: TODO\n",
                "        at com.example.myapp.MainViewModelTest.loadDataError(MainViewModelTest.kt:45)\n",
                "5 tests completed, 2 failed\n",
                "There were failing tests. See the report at: file:///home/user/MyApp/app/build/reports/tests/testDebugUnitTest/index.html\n",
                "BUILD FAILED in 22s\n",
                "4 actionable tasks: 1 executed, 3 up-to-date\n",
            ),
        ),
    ];
    for (argv, fixture_path, expected) in gradle_cases {
        let input = fixture(fixture_path);
        assert_eq!(
            build::dispatch_streams_argv(argv, &input, b"", 1, false).unwrap(),
            StreamFilterOutput::new(
                expected.as_bytes().to_vec(),
                Vec::new(),
                EvidenceClass::FactComplete,
            ),
            "argv {argv:?}",
        );
    }

    let kotlin = concat!(
        "> Task :app:compileKotlin\n",
        "w: file:///r/app/src/Cart.kt:3:7 'fun total()' is deprecated.\n",
        "w: file:///r/app/src/Cart.kt:9:1 Redundant call.\n",
        "w: file:///r/app/src/Cart.kt:12:7 'fun total()' is deprecated.\n",
        "w: file:///r/app/src/Cart.kt:12:7 'fun total()' is deprecated.\n",
        "w: file:///r/app/test/CartTest.kt:5:2 'fun total()' is deprecated.\n",
        "w: file:///r/app/test/CartTest.kt:8:4 Unused variable.\n",
        "w: file:///r/app/test/CartTest.kt:9:4 Unused variable.\n",
        "w: -Xjvm-default is deprecated.\n",
        "BUILD SUCCESSFUL in 2s\n",
    );
    assert_eq!(
        String::from_utf8(
            build::dispatch_streams_argv(&[b"gradle", b"build"], kotlin.as_bytes(), b"", 0, false)
                .unwrap()
                .stdout
        )
        .unwrap(),
        concat!(
            "> Task :app:compileKotlin\n",
            "w: 'fun total()' is deprecated. (in file:///r/app/)\n",
            "  src/Cart.kt:3:7 :12:7\n",
            "  test/CartTest.kt:5:2\n",
            "w: file:///r/app/src/Cart.kt:9:1 Redundant call.\n",
            "w: file:///r/app/test/CartTest.kt:8:4 :9:4 Unused variable.\n",
            "w: -Xjvm-default is deprecated.\n",
            "BUILD SUCCESSFUL in 2s\n",
        )
    );
}

#[test]
fn failed_gradle_and_maven_builds_keep_a_reason_the_filter_does_not_know() {
    for (command, routine, reason) in [
        (
            "gradle",
            "> Task :compileJava UP-TO-DATE\n",
            "> Task :test\nThe daemon disappeared\n",
        ),
        (
            "gradlew",
            "> Task :compileJava UP-TO-DATE\n",
            "> Task :spotlessCheck FAILED\n* What went wrong:\n\
             > The following files had format violations:\n      src/A.java\n",
        ),
        (
            "mvn",
            "[INFO] --- jar:3.4:jar (default) @ a ---\n",
            "[INFO] --- exec:3.1:java (default) @ a ---\nout of memory\n[INFO] BUILD FAILURE\n",
        ),
    ] {
        let report = [routine, reason].concat();
        let argv = [command.as_bytes(), b"verify"];
        let output = build::dispatch_streams_argv(&argv, report.as_bytes(), b"", 1, false).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), reason);
    }
}

#[test]
fn gradle_and_maven_show_what_a_task_or_goal_printed() {
    for (argv, report, shown) in [
        (
            ["gradle", "dependencies"],
            "> Task :prepare UP-TO-DATE\n> Task :dependencies\n\n+--- com.google.guava:guava:33.0.0-jre\n\n\
             BUILD SUCCESSFUL in 1s\n",
            "> Task :dependencies\n+--- com.google.guava:guava:33.0.0-jre\nBUILD SUCCESSFUL in 1s\n",
        ),
        (
            ["mvn", "dependency:tree"],
            "[INFO] --- clean:3.4:clean (default) @ a ---\n\
             [INFO] --- dependency:3.6:tree (default-cli) @ a ---\n\
             [INFO] +- org.slf4j:slf4j-api:jar:2.0.12:compile\n[INFO] BUILD SUCCESS\n",
            "[INFO] --- dependency:3.6:tree (default-cli) @ a ---\n\
             [INFO] +- org.slf4j:slf4j-api:jar:2.0.12:compile\n[INFO] BUILD SUCCESS\n",
        ),
    ] {
        let argv = argv.map(str::as_bytes);
        let output = build::dispatch_streams_argv(&argv, report.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), shown);
    }
}

#[test]
fn coloured_cargo_output_drops_downloads_and_compiled_crates() {
    let stderr = concat!(
        "\x1b[1m\x1b[92m    Updating\x1b[0m crates.io index\n",
        "\x1b[1m\x1b[92m     Locking\x1b[0m 2 packages to latest compatible versions\n",
        "\x1b[1m\x1b[92m Downloading\x1b[0m crates ...\n",
        "\x1b[1m\x1b[92m  Downloaded\x1b[0m itoa v1.0.19\n",
        "\x1b[1m\x1b[92m   Compiling\x1b[0m itoa v1.0.19\n",
        "\x1b[1m\x1b[92m   Compiling\x1b[0m net v0.1.0 (/repo)\n",
        "\x1b[1m\x1b[92m    Finished\x1b[0m `dev` profile [unoptimized] target(s) in 2.44s\n",
    );
    for argv in [
        &[b"cargo".as_slice(), b"build"][..],
        &[b"cargo", b"install", b"net"],
    ] {
        let output = build::dispatch_streams_argv(argv, b"", stderr.as_bytes(), 0, false).unwrap();
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            concat!(
                "     Locking 2 packages to latest compatible versions\n",
                "    Finished `dev` profile [unoptimized] target(s) in 2.44s\n",
                "cargo: 2 crates\n",
            ),
            "{argv:?}"
        );
    }
}

#[test]
fn swift_test_keeps_failures_skips_and_printed_text() {
    let stdout = concat!(
        "Test Suite 'All tests' started at 2026-12-25 00:03:02.958.\n",
        "Test Suite 'LibXCTests' started at 2026-12-25 00:03:02.964.\n",
        "Test Case '-[LibTests.LibXCTests testAdd]' started.\n",
        "Loaded:\n\n    /tmp/fixture.json\n",
        "/repo/Tests/LibTests.swift:5: error: -[LibTests.LibXCTests testAdd] : XCTAssertEqual failed: (\"2\") is not equal to (\"3\")\n",
        "Test Case '-[LibTests.LibXCTests testAdd]' failed (0.034 seconds).\n",
        "Test Case '-[LibTests.LibXCTests testSkip]' started.\n",
        "/repo/Tests/LibTests.swift:6: -[LibTests.LibXCTests testSkip] : Test skipped - needs network\n",
        "Test Case '-[LibTests.LibXCTests testSkip]' skipped (0.000 seconds).\n",
        "Test Case '-[LibTests.LibXCTests testSub]' started.\n",
        "Test Case '-[LibTests.LibXCTests testSub]' passed (0.000 seconds).\n",
        "Test Suite 'LibXCTests' failed at 2026-12-25 00:03:02.999.\n",
        "\t Executed 3 tests, with 1 test skipped and 1 failure (0 unexpected) in 0.034 (0.034) seconds\n",
        "Test Suite 'All tests' failed at 2026-12-25 00:03:02.999.\n",
        "\t Executed 3 tests, with 1 test skipped and 1 failure (0 unexpected) in 0.034 (0.040) seconds\n",
        "◇ Test run started.\n",
        "↳ Testing Library Version: 1902\n",
        "◇ Test swiftAdd() started.\n",
        "✘ Test swiftAdd() recorded an issue at LibTests.swift:8:25: Expectation failed: (Lib.add(2,2) → 4) == 5\n",
        "↳ math broke\n",
        "✔ Test swiftSub() passed after 0.001 seconds.\n",
        "✘ Test run with 2 tests in 0 suites failed after 0.001 seconds with 1 issue.\n",
    );
    let stderr = "[0/1] Planning build\nBuilding for debugging...\n[5/8] Compiling LibTests LibTests.swift\nBuild complete! (7.84s)\n";
    let output = build::dispatch_streams_argv(
        &[b"swift", b"test"],
        stdout.as_bytes(),
        stderr.as_bytes(),
        1,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "Loaded:\n\n    /tmp/fixture.json\n",
            "/repo/Tests/LibTests.swift:5: error: -[LibTests.LibXCTests testAdd] : XCTAssertEqual failed: (\"2\") is not equal to (\"3\")\n",
            "Test Case '-[LibTests.LibXCTests testAdd]' failed (0.034 seconds).\n",
            "/repo/Tests/LibTests.swift:6: -[LibTests.LibXCTests testSkip] : Test skipped - needs network\n",
            "Test Suite 'All tests' failed at 2026-12-25 00:03:02.999.\n",
            "\t Executed 3 tests, with 1 test skipped and 1 failure (0 unexpected) in 0.034 (0.040) seconds\n",
            "✘ Test swiftAdd() recorded an issue at LibTests.swift:8:25: Expectation failed: (Lib.add(2,2) → 4) == 5\n",
            "↳ math broke\n",
            "✘ Test run with 2 tests in 0 suites failed after 0.001 seconds with 1 issue.\n",
        )
    );
    assert_eq!(output.stderr, b"Build complete! (7.84s)\n");
}

#[test]
fn swift_build_shows_the_marked_source_line_once() {
    let stdout = concat!(
        "[3/4] Compiling Lib Lib.swift\n",
        "[3 / 4] Lib\n",
        "/repo/Lib.swift:2:26: warning: variable 'x' was never mutated\n",
        "1 | public func add() {}\n",
        "2 | public func warn() { var x = 1 }\n",
        "  |                          |- warning: variable 'x' was never mutated\n",
        "  |                          `- note: use 'let'\n",
        "3 | \n",
        "[4/4] Emitting module Lib\n",
        "Build complete! (0.40s)\n",
    );
    let output =
        build::dispatch_streams_argv(&[b"swift", b"build"], stdout.as_bytes(), b"", 0, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "/repo/Lib.swift:2:26: warning: variable 'x' was never mutated\n",
            "2 | public func warn() { var x = 1 }\n",
            "  |                          `- note: use 'let'\n",
            "Build complete! (0.40s)\n",
        )
    );
}

#[test]
fn swift_build_reports_an_error_from_two_compile_stages_once() {
    let first = concat!(
        "/repo/Lib.swift:3:14: error: invalid redeclaration of 'x'\n",
        "3 | let x: Int = 1\n",
        "/repo/Lib.swift:1:5: note: 'x' previously declared here\n",
        "1 | let x = 0\n",
    );
    // A different error keeps the note it shares with the first one.
    let second = concat!(
        "/repo/Lib.swift:4:14: error: invalid redeclaration of 'x'\n",
        "4 | let x: Int = 2\n",
        "/repo/Lib.swift:1:5: note: 'x' previously declared here\n",
        "1 | let x = 0\n",
    );
    let marked = |report: &str| {
        report
            .replace(
                "= 1\n",
                "= 1\n  |     `- error: invalid redeclaration of 'x'\n",
            )
            .replace(
                "= 2\n",
                "= 2\n  |     `- error: invalid redeclaration of 'x'\n",
            )
            .replace(
                "= 0\n",
                "= 0\n  |     `- note: 'x' previously declared here\n",
            )
    };
    let stdout = format!(
        "[3/4] Emitting module Lib\n{0}[4/4] Compiling Lib Lib.swift\n{0}{1}",
        marked(first),
        marked(second)
    );
    let output =
        build::dispatch_streams_argv(&[b"swift", b"build"], stdout.as_bytes(), b"", 1, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{first}{second}")
    );
}

#[test]
fn xcodebuild_drops_steps_and_keeps_diagnostics_and_failed_commands() {
    let stdout = concat!(
        "Command line invocation:\n",
        "    /Applications/Xcode.app/Contents/Developer/usr/bin/xcodebuild build\n\n",
        "CompileC /tmp/App.o /tmp/App.m normal arm64 (in target 'App' from project 'App')\n",
        "    cd /tmp\n",
        "    /Applications/Xcode.app/usr/bin/clang -c /tmp/App.m\n\n",
        "SwiftCompile normal arm64 /tmp/App.swift (in target 'App' from project 'App')\n",
        "    cd /tmp\n",
        "    builtin-swiftTaskExecution -- swift-frontend\n\n",
        "/tmp/App.swift:8:4: error: cannot find 'x' in scope\n",
        "    x()\n",
        "    ^\n",
        "Command SwiftCompile failed with a nonzero exit code\n",
        "Showing All Issues\n",
    );
    let stderr = concat!(
        "** BUILD FAILED **\n\n\n",
        "The following build commands failed:\n",
        "\tSwiftCompile normal arm64 /tmp/App.swift (in target 'App' from project 'App')\n",
        "(1 failure)\n",
    );
    let output = build::dispatch_streams_argv(
        &[b"xcodebuild", b"build"],
        stdout.as_bytes(),
        stderr.as_bytes(),
        65,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "/tmp/App.swift:8:4: error: cannot find 'x' in scope\n",
            "    x()\n",
            "    ^\n",
            "Command SwiftCompile failed with a nonzero exit code\n",
            "Showing All Issues\n",
        )
    );
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        stderr.replace("\n\n\n", "\n")
    );

    let list = b"Command line invocation:\n    /usr/bin/xcodebuild -list\n\nInformation about project \"App\":\n";
    let output =
        build::dispatch_streams_argv(&[b"xcodebuild", b"-list"], list, b"", 0, false).unwrap();
    assert_eq!(output.stdout, list);
}

#[test]
fn exact_modes_and_content_gates_preserve_both_streams() {
    let stdout = b"Build succeeded.\n";
    let stderr = b"query diagnostic\n";
    for argv in [
        &[b"dotnet".as_slice(), b"build", b"-getProperty:Version"][..],
        &[b"dotnet".as_slice(), b"build", b"/GETITEM:Compile"][..],
        &[b"dotnet".as_slice(), b"build", b"--getTargetResult:Build"][..],
        &[b"cargo".as_slice(), b"build", b"--help"][..],
    ] {
        assert_eq!(
            build::dispatch_streams_argv(argv, stdout, stderr, 0, false).unwrap(),
            StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact,),
            "argv {argv:?}",
        );
    }

    assert_eq!(
        build::dispatch_streams_argv(
            &[b"npm", b"run", b"build"],
            b"\xffvite v5.4.2 building for production...\n",
            b"\xfeopaque diagnostic\n",
            0,
            true,
        )
        .unwrap(),
        StreamFilterOutput::new(
            b"\xffvite v5.4.2 building for production...\n".to_vec(),
            b"\xfeopaque diagnostic\n".to_vec(),
            EvidenceClass::ByteExact,
        ),
    );

    let vite = fixture("vite_build.txt");
    for argv in [
        &[b"npm".as_slice(), b"run", b"lint"][..],
        &[b"npm".as_slice(), b"run", b"build"][..],
    ] {
        let input = if argv[2] == b"lint" {
            vite.as_slice()
        } else {
            b"application output without a build signature\n"
        };
        assert_eq!(
            build::dispatch_streams_argv(argv, input, b"", 0, false).unwrap(),
            StreamFilterOutput::new(input.to_vec(), Vec::new(), EvidenceClass::ByteExact),
            "argv {argv:?}",
        );
    }

    assert_eq!(
        build::dispatch_streams_argv(
            &[b"dotnet", b"build", b"--", b"-getProperty:Version"],
            b"MSBuild version 17.8.3+195e7f5a3 for .NET\nBuild succeeded.\n",
            b"",
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            b"Build succeeded.\n".to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );
}

#[test]
fn command_paths_and_failure_boundaries_are_preserved() {
    assert_eq!(
        build::dispatch_streams_argv(
            &[b"/usr/local/bin/cargo", b"build"],
            b"   Compiling demo v0.1.0\n    Finished dev [unoptimized] target(s) in 0.1s\n",
            b"",
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            b"cargo: Finished dev; 1 crates\n".to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );

    let stdout = b"   Compiling demo v0.1.0\n";
    let stderr = b"linker terminated unexpectedly\n";
    assert_eq!(
        build::dispatch_streams_argv(&[b"cargo", b"build"], stdout, stderr, 1, false).unwrap(),
        StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact,),
    );

    assert_eq!(
        build::dispatch_streams_argv(
            &[b"npm", b"run", b"build"],
            b"vite v5.4.2 building for production...\ntransforming...\n",
            b"Error: plugin exploded\n",
            1,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            b"vite v5.4.2 building for production...\ntransforming...\n".to_vec(),
            b"Error: plugin exploded\n".to_vec(),
            EvidenceClass::ByteExact,
        ),
    );
}

#[test]
fn build_truncation_notice_names_tapas_raw_mode() {
    let mut input = b"webpack 5.0 compiled with 201 errors\n".to_vec();
    for index in 0..201 {
        input.extend_from_slice(format!("ERROR in src/file-{index}.js\n").as_bytes());
    }

    let output = build::dispatch_streams_argv(&[b"webpack"], &input, b"", 1, false).unwrap();

    assert!(
        output
            .stdout
            .windows(b"(tapas: omitted ".len())
            .any(|window| window == b"(tapas: omitted ")
    );
    assert!(
        output
            .stdout
            .windows(b"rerun with tapas --raw".len())
            .any(|window| window == b"rerun with tapas --raw")
    );
}

#[test]
fn direct_vite_esbuild_and_cmake_routes_require_finite_argv_and_known_grammar() {
    let vite = fixture("vite_build.txt");
    let direct = build::dispatch_streams_argv(&[b"vite", b"build"], &vite, b"", 0, false).unwrap();
    assert_eq!(direct.evidence, EvidenceClass::PotentiallyLossy);
    assert!(
        direct
            .stdout
            .windows(b"assets x10".len())
            .any(|part| part == b"assets x10")
    );

    let vite_eight = concat!(
        "vite v8.2.1 building client environment for production...\n",
        "transforming...\n",
        "\u{2713} 4 modules transformed.\n",
        "rendering chunks...\n",
        "computing gzip size...\n",
        "dist/index.html 0.09 kB \u{2502} gzip: 0.10 kB\n",
        "dist/assets/index.js 0.77 kB \u{2502} gzip: 0.45 kB\n",
        "\u{2713} built in 26ms\n",
    );
    let current =
        build::dispatch_streams_argv(&[b"vite", b"build"], vite_eight.as_bytes(), b"", 0, false)
            .unwrap();
    assert_eq!(current.evidence, EvidenceClass::PotentiallyLossy);
    assert!(current.stdout.len() < vite_eight.len());
    assert!(
        current
            .stdout
            .windows(b"vite v8.2.1".len())
            .any(|part| part == b"vite v8.2.1")
    );
    assert!(
        current
            .stdout
            .windows(b"index.js 0.77 kB".len())
            .any(|part| part == b"index.js 0.77 kB")
    );
    assert!(
        current
            .stdout
            .windows(b"built in 26ms".len())
            .any(|part| part == b"built in 26ms")
    );

    let esbuild = fixture("esbuild_build.txt");
    for argv in [
        &[
            b"esbuild".as_slice(),
            b"src/app.ts",
            b"--outfile=dist/app.js",
        ][..],
        &[b"esbuild".as_slice(), b"src/app.ts", b"--outdir", b"dist"][..],
    ] {
        let output = build::dispatch_streams_argv(argv, &esbuild, b"", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy, "{argv:?}");
        assert_eq!(output.stdout, b"dist/app.js 12.3kb\nDone in 8ms\n");
    }

    let cmake = fixture("cmake_configure.txt");
    for argv in [
        &[b"cmake".as_slice(), b"-S", b".", b"-B", b"build"][..],
        &[b"cmake", b"-Bbuild"],
        &[b"cmake", b"--preset", b"dev"],
    ] {
        let configured = build::dispatch_streams_argv(argv, &cmake, b"", 0, false).unwrap();
        assert_eq!(configured.evidence, EvidenceClass::PotentiallyLossy);
        assert_eq!(configured.stdout, b"-- Configuring done (0.2s)\n-- Generating done (0.1s)\n-- Build files have been written to: /tmp/build\n");
    }

    let built = build::dispatch_streams_argv(
        &[b"cmake", b"--build", b"build"],
        b"[ 50%] Building C object app.o\n[100%] Built target app\n",
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(built.evidence, EvidenceClass::PotentiallyLossy);
    assert_eq!(built.stdout, b"[100%] Built target app\n");

    let failed = build::dispatch_streams_argv(
        &[b"esbuild", b"src/app.ts", b"--outfile=dist/app.js"],
        b"",
        b"error: Could not resolve './missing'\n",
        1,
        false,
    )
    .unwrap();
    assert_eq!(failed.evidence, EvidenceClass::ByteExact);
    assert_eq!(failed.stderr, b"error: Could not resolve './missing'\n");

    for argv in [
        &[b"vite".as_slice(), b"dev"][..],
        &[b"esbuild".as_slice(), b"src/app.ts"][..],
        &[b"cmake".as_slice(), b"-E", b"env"][..],
        &[b"cmake".as_slice(), b"--trace", b"-S", b"."][..],
    ] {
        let output = build::dispatch_streams_argv(argv, &esbuild, b"opaque\n", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::ByteExact, "{argv:?}");
    }

    let after_terminator = build::dispatch_streams_argv(
        &[b"esbuild", b"src/app.ts", b"--outfile=x", b"--", b"--watch"],
        &esbuild,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(after_terminator.evidence, EvidenceClass::PotentiallyLossy);
}

#[test]
fn docker_build_shows_what_the_steps_print_when_asked_for_plain_progress() {
    let report = concat!(
        "#1 [internal] load build definition from Dockerfile\n",
        "#1 transferring dockerfile: 227B done\n",
        "#1 DONE 0.0s\n\n",
        "#4 [2/2] RUN ls /app\n",
        "#4 0.211 cart.js\n",
        "#4 DONE 0.3s\n",
    );
    for argv in [
        vec!["docker", "build", "--progress=plain", "."],
        vec!["docker", "buildx", "build", "--progress", "plain", "."],
    ] {
        let argv: Vec<&[u8]> = argv.iter().map(|argument| argument.as_bytes()).collect();
        let output = build::dispatch_streams_argv(&argv, b"", report.as_bytes(), 0, false).unwrap();
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "[2/2] RUN ls /app\ncart.js\n"
        );
    }
}

#[test]
fn docker_buildkit_counts_each_completed_step_once() {
    let progress = b"#2 DONE 0.1s\n#1 DONE 0.2s\n#2 DONE\n#3 exporting layers done\n";
    let output =
        build::dispatch_streams_argv(&[b"docker", b"build", b"."], progress, b"", 0, false)
            .unwrap();
    assert_eq!(output.stdout, b"BuildKit: 2 steps completed\n");
}

#[test]
fn docker_build_keeps_warnings_and_every_image() {
    let progress = concat!(
        "#1 [internal] load build definition from Dockerfile\n",
        "#1 WARNING: FromAsCasing: 'as' and 'FROM' keywords' casing do not match (line 1)\n",
        "#1 DONE 0.0s\n\n",
        "#2 [2/2] RUN npm ci\n",
        "#2 4.211 npm warn deprecated request@2.88.2\n",
        "#2 6.002 3 vulnerabilities (1 moderate, 2 high)\n",
        "#2 DONE 6.4s\n\n",
        "#3 exporting layers 0.1s done\n",
        "#3 writing image sha256:9f0c done\n",
        "#3 naming to docker.io/library/app:1.4.2 done\n",
        "#3 naming to docker.io/library/app:latest done\n",
        "#3 DONE 0.1s\n",
    );
    let argv = [&b"docker"[..], b"build", b"."];
    let output = build::dispatch_streams_argv(&argv, b"", progress.as_bytes(), 0, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        concat!(
            "BuildKit: 3 steps completed\n",
            "WARNING: FromAsCasing: 'as' and 'FROM' keywords' casing do not match (line 1)\n",
            "npm warn deprecated request@2.88.2\n",
            "3 vulnerabilities (1 moderate, 2 high)\n",
            "writing image sha256:9f0c done\n",
            "image: docker.io/library/app:1.4.2\n",
            "image: docker.io/library/app:latest\n",
        )
    );
}

#[test]
fn docker_pull_drops_the_progress_of_each_layer() {
    let pull = b"latest: Pulling from library/alpine\n4bcff63911fc: Pulling fs layer\n4bcff63911fc: Pull complete\nDigest: sha256:1e42\nStatus: Downloaded newer image for alpine:latest\n";
    let argv = [&b"docker"[..], b"pull", b"alpine"];
    let output = build::dispatch_streams_argv(&argv, pull, b"", 0, false).unwrap();
    assert_eq!(
        output.stdout,
        b"latest: Pulling from library/alpine\nDigest: sha256:1e42\nStatus: Downloaded newer image for alpine:latest\n"
    );
}

#[test]
fn docker_buildkit_routes_compact_recognized_human_progress() {
    let success = fixture("docker_buildkit_success.txt");
    for argv in [
        &[b"docker".as_slice(), b"build", b"."][..],
        &[b"docker".as_slice(), b"buildx", b"build", b"."][..],
        &[b"docker".as_slice(), b"compose", b"build"][..],
        &[b"docker-compose".as_slice(), b"build"][..],
    ] {
        let output = build::dispatch_streams_argv(argv, &success, b"", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy, "{argv:?}");
        assert_eq!(
            output.stdout,
            b"BuildKit: 5 steps completed\nimage: docker.io/library/demo:latest\n"
        );
    }

    let stderr_only =
        build::dispatch_streams_argv(&[b"docker", b"build", b"."], b"", &success, 0, false)
            .unwrap();
    assert!(stderr_only.stdout.is_empty());
    assert_eq!(
        stderr_only.stderr,
        b"BuildKit: 5 steps completed\nimage: docker.io/library/demo:latest\n"
    );
    assert_eq!(stderr_only.evidence, EvidenceClass::PotentiallyLossy);

    let warning = b"\n 1 warning found (use docker --debug to expand):\n - FromAsCasing: 'as' and 'FROM' keywords' casing do not match (line 1)\n";
    let warned = [&success[..], warning].concat();
    let output =
        build::dispatch_streams_argv(&[b"docker", b"build", b"."], b"", &warned, 0, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "image: docker.io/library/demo:latest\nBuildKit: 5 steps completed\n 1 warning found (use docker --debug to expand):\n - FromAsCasing: 'as' and 'FROM' keywords' casing do not match (line 1)\n"
    );

    let rawjson = fixture("docker_buildkit_rawjson.txt");
    let output = build::dispatch_streams_argv(
        &[b"docker", b"build", b"--progress=rawjson", b"."],
        &rawjson,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.evidence, EvidenceClass::ByteExact);

    let output = build::dispatch_streams_argv(
        &[b"docker", b"build", b"--progress", b"rawjson", b"."],
        &rawjson,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.evidence, EvidenceClass::ByteExact);

    let terminated = build::dispatch_streams_argv(
        &[b"docker", b"build", b".", b"--", b"--progress=rawjson"],
        &success,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(terminated.evidence, EvidenceClass::PotentiallyLossy);
}

#[test]
fn large_build_fixtures_match_the_pinned_wrapper_oracles() {
    let cargo_expected = concat!(
        "warning: unused import: `std::collections::HashMap`\n",
        " --> src/lib.rs:3:5\n",
        "  |\n",
        "3 | use std::collections::HashMap;\n",
        "  |     ^^^^^^^^^^^^^^^^^^^^^^^^^\n",
        "warning: variable does not need to be mutable\n",
        " --> src/core.rs:77:9\n",
        "  |\n",
        "77 |     let mut tally = 0;\n",
        "  |         ----^^^^^\n",
        "error[E0308]: mismatched types\n",
        " --> src/main.rs:17:5\n",
        "  |\n",
        "17 |     return x;\n",
        "  |     ^^^^^^^^ expected `()`, found integer\n",
        "cargo: Finished dev; 500 crates\n",
    );
    assert_eq!(
        build::dispatch_streams_argv(
            &[b"cargo", b"build"],
            &fixture("large/cargo_build.txt"),
            b"",
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            cargo_expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );

    let go_expected = concat!(
        "internal/auth/token.go:42:9: error: declared and not used: claims\n",
        "internal/auth/token.go:51:2: error: cannot use invalid (type untyped int) as type string in argument to fmt.Println\n",
        "Compiled 500 (go)\n",
    );
    assert_eq!(
        build::dispatch_streams_argv(
            &[b"go", b"build", b"./..."],
            &fixture("large/go_build.txt"),
            b"",
            1,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            go_expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::FactComplete,
        ),
    );

    let make_expected = concat!(
        "src/mod_150.c:32:12: warning: unused variable 'tmp' [-Wunused-variable]\n",
        "src/mod_350.c:18:9: warning: implicit declaration of function 'do_thing' [-Wimplicit-function-declaration]\n",
        "Compiled 501 (make)\n",
    );
    assert_eq!(
        build::dispatch_streams_argv(&[b"make"], &fixture("large/make_build.txt"), b"", 0, false,)
            .unwrap(),
        StreamFilterOutput::new(
            make_expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );
}

#[test]
fn cargo_tree_keeps_section_headers_with_the_entries_they_describe() {
    let input = concat!(
        "app v0.1.0 (/work)\n",
        "├── sha2 v0.10.9\n",
        "│   ├── typenum v1.20.1\n",
        "│   [build-dependencies]\n",
        "│   └── version_check v0.9.5\n",
        "└── libc v0.2.189 (*)\n",
        "[dev-dependencies]\n",
        "└── libc v0.2.189\n",
    );
    let expected = concat!(
        "app v0.1.0 (/work)\n",
        " sha2 v0.10.9\n",
        "  typenum v1.20.1\n",
        "  [build-dependencies]\n",
        "  version_check v0.9.5\n",
        " libc v0.2.189 (*)\n",
        "[dev-dependencies]\n",
        " libc v0.2.189\n",
    );

    let output =
        build::dispatch_streams_argv(&[b"cargo", b"tree"], input.as_bytes(), b"", 0, false)
            .unwrap();

    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn compiler_errors_in_a_build_lose_their_source_and_keep_their_notes() {
    let build = concat!(
        "[1/3] Building C object ok.c.o\n",
        "[2/3] Building C object a.c.o\n",
        "FAILED: a.c.o\n",
        "/usr/bin/cc -Wall -o a.c.o -c ../a.c\n",
        "../a.c: In function 'main':\n",
        "../a.c:8:11: error: too few arguments to function 'add'\n",
        "    8 |   int r = add(1);\n",
        "      |           ^~~\n",
        "../a.h:3:5: note: declared here\n",
        "    3 | int add(int a, int b);\n",
        "      |     ^~~\n",
        "ninja: build stopped: subcommand failed.\n",
    );
    let output =
        build::dispatch_streams_argv(&[b"ninja"], build.as_bytes(), b"", 1, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "FAILED: a.c.o\n",
            "/usr/bin/cc -Wall -o a.c.o -c ../a.c\n",
            "../a.c: In function 'main':\n",
            "../a.c:8:11: error: too few arguments to function 'add'\n",
            "    ../a.h:3:5 note: declared here\n",
            "ninja: build stopped: subcommand failed.\n",
        )
    );

    // Lines of other tools in the same recipe stay exactly as they are.
    let report = "a.c:8:11: warning: unused variable 'r' [-Wunused-variable]\n    8 |   int r;\n      |       ^\n1 | smoke | failed\n2 + 2 = 5 expected 4\n\n  | a | b |  \n";
    let output =
        build::dispatch_streams_argv(&[b"make"], b"", report.as_bytes(), 0, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "a.c:8:11: warning: unused variable 'r' [-Wunused-variable]\n1 | smoke | failed\n2 + 2 = 5 expected 4\n\n  | a | b |  \n"
    );
}

#[test]
fn cargo_names_the_other_manifests_of_a_repeated_warning_once() {
    let warning = |name: &str| {
        format!(
            "warning: {name}/Cargo.toml: unused manifest key `lints.cargo`\n\
             consider passing `-Zcargo-lints` to enable this feature.\n\
             warning: `{name}` (manifest) generated 1 warning\n"
        )
    };
    let input = ["a", "b", "c", "d", "e", "f"].map(warning).concat()
        + "warning: g/Cargo.toml: unused manifest key: package.foo\n\
           consider passing `-Zcargo-lints` to enable this feature.\n";
    let output =
        build::dispatch_streams_argv(&[b"cargo", b"build"], b"", input.as_bytes(), 0, false)
            .unwrap();
    assert_eq!(
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap(),
        "warning: a/Cargo.toml: unused manifest key `lints.cargo` \
         [also: b/Cargo.toml, c/Cargo.toml, d/Cargo.toml and 2 more]\n\
         consider passing `-Zcargo-lints` to enable this feature.\n\
         warning: g/Cargo.toml: unused manifest key: package.foo\n\
         consider passing `-Zcargo-lints` to enable this feature.\n"
    );
}

#[test]
fn dotnet_shows_a_repeated_warning_once_with_its_files() {
    let input = "     1>Project \"/r/App.slnx\" (1) is building \"/r/src/Lib/Lib.csproj\" (4:2) on node 1 (default targets).\n   \
                 4:2>CoreClean:\n         Creating directory \"obj/Debug/net9.0/\".\n     \
                 3>Done Building Project \"/r/src/Core.csproj\" (default targets).\n     \
                 4>Done Building Project \"/r/src/Lib/Lib.csproj\" (default targets) -- FAILED.\n\
                 /r/src/Lib/Model/A.cs(2,3): warning CA1819: Use a list [/r/src/Lib/Lib.csproj]\n\
                 /r/src/Lib/Model/A.cs(5,1): warning CS8625: Cannot be null. [/r/src/Lib/Lib.csproj]\n\
                 /r/src/Lib/A.cs(7,1): error CS1002: ; expected [/r/src/Lib/Lib.csproj]\n\
                 /r/src/Lib/B.cs(4,1): warning CA1819: Use a list [/r/src/Lib/Lib.csproj]\n\
                 /r/src/Lib/Model/A.cs(9,3): warning CA1819: Use a list [/r/src/Lib/Lib.csproj]\n\
                 /r/src/Lib/Model/A.cs(6,1): warning CS8625: Cannot be null. [/r/src/Lib/Lib.csproj]\n\
                 /r/src/Lib/B.cs(7,1): error CS1002: ; expected [/r/src/Lib/Lib.csproj]\n\
                 Build FAILED.\n";
    let output =
        build::dispatch_streams_argv(&[b"dotnet", b"build"], input.as_bytes(), b"", 1, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "     4>Done Building Project \"/r/src/Lib/Lib.csproj\" (default targets) -- FAILED.\n\
         warning CA1819: Use a list (in /r/src/Lib/)\n  Model/A.cs(2,3)(9,3)\n  B.cs(4,1)\n\
         /r/src/Lib/Model/A.cs(5,1)(6,1): warning CS8625: Cannot be null.\n\
         /r/src/Lib/A.cs(7,1): error CS1002: ; expected\n\
         /r/src/Lib/B.cs(7,1): error CS1002: ; expected\n\
         Build FAILED.\n"
    );
}

#[test]
fn repeated_warnings_keep_the_lines_below_them_and_their_files() {
    let cases: [(&[&[u8]], &str, &str); 3] = [
        (
            &[b"dotnet", b"build"],
            "/r/src/A/A.csproj : warning NU1903: Package 'X' 1.0 is vulnerable [/r/test/T.csproj]\n\
             /r/src/B/B.csproj : warning NU1903: Package 'X' 1.0 is vulnerable [/r/test/T.csproj]\n\
             /r/src/A/A.csproj : warning NU1903: Package 'X' 1.0 is vulnerable [/r/test/U.csproj]\n\
             /r/src/A/A.csproj : error NU1605: Downgrade of 'Y' [/r/test/T.csproj]\n",
            "warning NU1903: Package 'X' 1.0 is vulnerable (in /r/src/)\n  A/A.csproj\n  B/B.csproj\n\
             /r/src/A/A.csproj : error NU1605: Downgrade of 'Y' [/r/test/T.csproj]\n",
        ),
        (
            &[b"make", b"jar"],
            "[INFO] --- compiler:3.16.0:compile (default-compile) @ core ---\n\
             [WARNING] /r/core/A.java:[3,5] non-varargs call;\n  cast to Object\n\
             [WARNING] /r/core/B.java:[4,1] non-varargs call;\n  cast to String\n\
             [INFO] --- compiler:3.16.0:compile (default-compile) @ web ---\n\
             [WARNING] /r/web/C.java:[7,9] non-varargs call;\n  cast to Object\n\
             [WARNING] No tests [see docs] found: skipped\n",
            "[INFO] --- compiler:3.16.0:compile (default-compile) @ core ---\n\
             [WARNING] non-varargs call; (in /r/)\n  cast to Object\n  core/A.java:[3,5]\n  web/C.java:[7,9]\n\
             [WARNING] /r/core/B.java:[4,1] non-varargs call;\n  cast to String\n\
             [INFO] --- compiler:3.16.0:compile (default-compile) @ web ---\n\
             [WARNING] No tests [see docs] found: skipped\n",
        ),
        (
            &[b"make", b"apk"],
            "> Task :app:compileKotlin\n\
             w: file:///r/A.kt:3:5 Type mismatch:\n    expected String\n\
             w: file:///r/B.kt:9:1 Type mismatch:\n    expected Boolean\n",
            "> Task :app:compileKotlin\n\
             w: file:///r/A.kt:3:5 Type mismatch:\n    expected String\n\
             w: file:///r/B.kt:9:1 Type mismatch:\n    expected Boolean\n",
        ),
    ];
    for (argv, input, expected) in cases {
        // An unchanged output has no result.
        let output = build::dispatch_streams_argv(argv, input.as_bytes(), b"", 0, false)
            .map_or(input.as_bytes().to_vec(), |output| output.stdout);
        assert_eq!(String::from_utf8(output).unwrap(), expected, "{argv:?}");
    }
}

#[test]
fn failed_image_build_shows_what_the_failed_step_ran() {
    let build = "#1 [internal] load build definition from Dockerfile\n\
        #1 transferring dockerfile: 227B done\n\
        #1 DONE 0.0s\n\n\
        #2 [1/4] FROM docker.io/library/node:22\n\
        #2 sha256:7150aa69525b95f82b3df6a61a002f82 2.35MB / 2.35MB 0.2s done\n\
        #2 DONE 1.2s\n\n\
        #3 [2/4] RUN npm ci\n\
        #3 2.100 npm warn deprecated left-pad@1.3.0: use padStart\n\
        #3 2.300 added 53 packages in 2s\n\
        #3 2.310 warning: pass -Wno to hide\n\
        #3 2.320 cc -Werror=format -c a.c\n\
        Deploy URL: https://x.test\n\
        #3 DONE 2.4s\n\n\
        #4 [3/4] RUN npm run build\n\
        #4 0.400 src/a.ts(4,2): cannot find name x\n\
        #4 ...\n\n\
        #5 [lint 1/1] RUN npm run lint\n\
        #5 0.500 linting\n\
        #5 CANCELED\n\n\
        #4 [3/4] RUN npm run build\n\
        #4 0.700 exit 2\n\
        #4 ERROR: process \"npm run build\" did not complete successfully: exit code: 2\n";
    let summary = "Dockerfile:4\n\
        --------------------\n   4 | >>> RUN npm run build\n--------------------\n\
        ERROR: failed to solve: process \"npm run build\" did not complete successfully: exit code: 2\n";
    let repeated = "------\n > [3/4] RUN npm run build:\n0.400 src/a.ts(4,2): cannot find name x\n0.700 exit 2\n------\n";
    let input = format!("{build}{repeated}{summary}");
    let expected = format!(
        "npm warn deprecated left-pad@1.3.0: use padStart\n\
         warning: pass -Wno to hide\n\
         BuildKit: 3 steps completed\n\
         Deploy URL: https://x.test\n\
         #4 [3/4] RUN npm run build\n\
         src/a.ts(4,2): cannot find name x\n\
         exit 2\n\
         #4 ERROR: process \"npm run build\" did not complete successfully: exit code: 2\n{summary}"
    );
    for argv in [
        &[b"docker".as_slice(), b"build", b"."][..],
        &[b"make", b"image"],
    ] {
        let output = build::dispatch_streams_argv(argv, b"", input.as_bytes(), 1, false).unwrap();
        assert_eq!(String::from_utf8(output.stderr).unwrap(), expected);
    }

    // A build that was stopped has no failed step, so the step it was in stays whole.
    let stopped = "#1 [1/2] FROM alpine\n#1 DONE 0.1s\n\n#2 [2/2] RUN sleep 99\n#2 0.100 waiting for db\n#2 CANCELED\n";
    let output =
        build::dispatch_streams_argv(&[b"make", b"image"], b"", stopped.as_bytes(), 1, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "BuildKit: 1 steps completed\n#2 [2/2] RUN sleep 99\nwaiting for db\n#2 CANCELED\n"
    );
}

#[test]
fn scripts_that_pass_sum_up_the_chunks_of_a_vite_build() {
    let chunks: String = (1..=9)
        .map(|size| format!("dist/assets/page{size}.js   {size}.00 kB │ gzip: 0.10 kB\n"))
        .collect();
    let few = "dist/server.js  4.00 kB │ gzip: 1.20 kB\n";
    let before = "> tsc && vite build\n\nvite v8.4.6 building client environment\n";
    let after = "✓ built in 60ms\nCopied 12 files to public\n";
    let report = format!("{before}{chunks}{after}{few}");
    let expected = format!(
        "{before}assets x9; largest:\n\
         - dist/assets/page9.js 9.00 kB │ gzip: 0.10 kB\n- dist/assets/page8.js 8.00 kB │ gzip: 0.10 kB\n\
         - dist/assets/page7.js 7.00 kB │ gzip: 0.10 kB\n- dist/assets/page6.js 6.00 kB │ gzip: 0.10 kB\n\
         - dist/assets/page5.js 5.00 kB │ gzip: 0.10 kB\n{after}{few}"
    );
    let script: &[&[u8]] = &[b"npm", b"run", b"build:prod"];
    let make: &[&[u8]] = &[b"make", b"web"];
    let run = |argv, exit_code| {
        let dispatch = if argv == script {
            tapas::filters::test_tools::dispatch_streams_argv
        } else {
            build::dispatch_streams_argv
        };
        let output = dispatch(argv, report.as_bytes(), b"", exit_code, false).unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    for argv in [script, make] {
        assert_eq!(run(argv, 0), expected);
        assert_eq!(run(argv, 1), report);
    }
}

#[test]
fn make_groups_findings_of_linters_without_a_closing_line() {
    let report = "flake8 src\n\
        ./src/cart.py:1:1: F401 'os' imported but unused\n\
        ./src/cart.py:12:80: E501 line too long (92 > 79 characters)\n\
        ./src/cart.py:44:80: E501 line too long (92 > 79 characters)\n\
        ./src/order.py:3:80: E501 line too long (92 > 79 characters)\n\
        make: *** [lint] Error 1\n\
        12:00:01: worker started\n\
        12:00:02: worker started\n\
        12:00:03: worker started\n";
    let output =
        build::dispatch_streams_argv(&[b"make", b"lint"], report.as_bytes(), b"", 2, false)
            .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "flake8 src\n\
         ./src/cart.py\n  1:1 F401 'os' imported but unused\n  \
         12:80, 44:80 E501 line too long (92 > 79 characters)\n\
         ./src/order.py:3:80: E501 line too long (92 > 79 characters)\n\
         make: *** [lint] Error 1\n\
         12:00:01: worker started\n12:00:02: worker started\n12:00:03: worker started\n"
    );
}
