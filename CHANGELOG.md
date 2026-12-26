# Changelog

All notable changes to Tapas are recorded here.

## [1.2.0](https://github.com/nkootstra/tapas/compare/v1.1.0...v1.2.0) - 2026-12-26

### Minor changes

- support prek ([#543](https://github.com/nkootstra/tapas/pull/543))
- count repeated Postgres messages and server lines in job logs ([#532](https://github.com/nkootstra/tapas/pull/532))
- show what image builds print with plain progress ([#517](https://github.com/nkootstra/tapas/pull/517))
- shorten more reports after tail, such as job logs and Maven builds ([#510](https://github.com/nkootstra/tapas/pull/510))
- leave standard library frames out of Rust backtraces ([#508](https://github.com/nkootstra/tapas/pull/508))
- show what several failed jobs print once ([#507](https://github.com/nkootstra/tapas/pull/507))
- show repeated Maven and NuGet warnings once ([#506](https://github.com/nkootstra/tapas/pull/506))
- group flake8 findings in scripts ([#505](https://github.com/nkootstra/tapas/pull/505))
- sum up Vite chunks in scripts of any name ([#504](https://github.com/nkootstra/tapas/pull/504))
- shorten PHPStan reports ([#503](https://github.com/nkootstra/tapas/pull/503))
- shorten svelte-check and astro check ([#502](https://github.com/nkootstra/tapas/pull/502))
- shorten tools started in containers and by more launchers ([#501](https://github.com/nkootstra/tapas/pull/501))
- support poetry and pdm installs ([#500](https://github.com/nkootstra/tapas/pull/500))
- support Nx, Lerna and vue-tsc ([#497](https://github.com/nkootstra/tapas/pull/497))
- see through coverage, c8, nyc, pdm run and hatch run ([#495](https://github.com/nkootstra/tapas/pull/495))
- support Pest and artisan test ([#494](https://github.com/nkootstra/tapas/pull/494))
- support deno test, bundle install and sphinx-build ([#493](https://github.com/nkootstra/tapas/pull/493))
- show only failures and printed text of deno test in scripts ([#492](https://github.com/nkootstra/tapas/pull/492))
- leave installed packages and image layers out of script output ([#490](https://github.com/nkootstra/tapas/pull/490))

### Patch changes

- name the hooks that pre-commit skipped ([#542](https://github.com/nkootstra/tapas/pull/542))
- shorten what RSpec repeats in a report with failures ([#540](https://github.com/nkootstra/tapas/pull/540))
- keep the source that flake8 --show-source and pytest --tb=long ask for ([#539](https://github.com/nkootstra/tapas/pull/539))
- shorten playbook runs that print a warning ([#538](https://github.com/nkootstra/tapas/pull/538))
- show the command of a failed ninja step and the output of ninja -t ([#537](https://github.com/nkootstra/tapas/pull/537))
- count the new cops that RuboCop lists on every run ([#536](https://github.com/nkootstra/tapas/pull/536))
- leave progress bars out of Playwright browser downloads ([#535](https://github.com/nkootstra/tapas/pull/535))
- leave passed tests out of failed ctest runs ([#534](https://github.com/nkootstra/tapas/pull/534))
- show what explains a job that fails with a bare exit 1 ([#533](https://github.com/nkootstra/tapas/pull/533))
- say when text printed by passed Go tests was left out ([#531](https://github.com/nkootstra/tapas/pull/531))
- show the skipped test files when a filter matches no Jest or Vitest test ([#530](https://github.com/nkootstra/tapas/pull/530))
- name every package in short Poetry and script installs ([#529](https://github.com/nkootstra/tapas/pull/529))
- show the commands that dry runs and verbose builds print ([#528](https://github.com/nkootstra/tapas/pull/528))
- keep every error of long web builds and more names in ls ([#527](https://github.com/nkootstra/tapas/pull/527))
- show full commit messages in short git logs ([#526](https://github.com/nkootstra/tapas/pull/526))
- show all names in tree and keep values and details in listings ([#525](https://github.com/nkootstra/tapas/pull/525))
- keep the hints of Biome and the lines they point to ([#524](https://github.com/nkootstra/tapas/pull/524))
- keep text printed by examples in RSpec documentation output ([#523](https://github.com/nkootstra/tapas/pull/523))
- keep Node.js warnings, task totals and failed commands of builds ([#522](https://github.com/nkootstra/tapas/pull/522))
- show skipped tests and package paths of Maven builds ([#521](https://github.com/nkootstra/tapas/pull/521))
- keep deprecation messages and all package names of installs ([#520](https://github.com/nkootstra/tapas/pull/520))
- show authors and dates in git log ([#519](https://github.com/nkootstra/tapas/pull/519))
- keep sent headers, address and certificate dates of curl -v ([#518](https://github.com/nkootstra/tapas/pull/518))
- keep lines of Prettier that are not a known status ([#516](https://github.com/nkootstra/tapas/pull/516))
- show why cargo tests were ignored ([#515](https://github.com/nkootstra/tapas/pull/515))
- show what linters and tests printed in a passed JavaScript test run ([#514](https://github.com/nkootstra/tapas/pull/514))
- show what tests printed in a passed pytest run ([#513](https://github.com/nkootstra/tapas/pull/513))
- show the tests that did not run in a passed Go test run ([#512](https://github.com/nkootstra/tapas/pull/512))
- keep what successful Gradle and Maven tasks print ([#511](https://github.com/nkootstra/tapas/pull/511))
- keep the reason of every failed Gradle or Maven build ([#509](https://github.com/nkootstra/tapas/pull/509))
- leave the function table for debuggers out of the macOS binary ([#499](https://github.com/nkootstra/tapas/pull/499))
- shorten coloured Vitest, Playwright, RSpec and stylelint reports ([#498](https://github.com/nkootstra/tapas/pull/498))
- drop passing mocha and Node tests from coloured output ([#496](https://github.com/nkootstra/tapas/pull/496))

## [1.1.0](https://github.com/nkootstra/tapas/compare/v1.0.0...v1.1.0) - 2026-12-25

### Minor changes

- shorten failed image builds and image builds in scripts ([#489](https://github.com/nkootstra/tapas/pull/489))
- shorten pip installs and pre-commit hooks in scripts ([#488](https://github.com/nkootstra/tapas/pull/488))
- shorten linter reports printed by scripts and pre-commit ([#487](https://github.com/nkootstra/tapas/pull/487))
- support just, tox and nox ([#486](https://github.com/nkootstra/tapas/pull/486))
- shorten test reports printed by make and npm scripts ([#485](https://github.com/nkootstra/tapas/pull/485))
- leave the file list out of published npm packages ([#484](https://github.com/nkootstra/tapas/pull/484))
- print a Playwright error once when its retries repeat it ([#483](https://github.com/nkootstra/tapas/pull/483))
- shorten Playwright runs inside scripts and CI logs ([#482](https://github.com/nkootstra/tapas/pull/482))
- leave passed tests out of parallel pytest runs ([#481](https://github.com/nkootstra/tapas/pull/481))
- shorten rails test ([#480](https://github.com/nkootstra/tapas/pull/480))
- leave succeeded requests out of a Dependabot log ([#479](https://github.com/nkootstra/tapas/pull/479))
- leave passed Ruby tests out of rake and job logs ([#478](https://github.com/nkootstra/tapas/pull/478))
- shorten rspec and rubocop when the format has a short name ([#477](https://github.com/nkootstra/tapas/pull/477))
- shorten tools run with bundle exec and php ([#476](https://github.com/nkootstra/tapas/pull/476))
- show a long type once in a TypeScript error ([#475](https://github.com/nkootstra/tapas/pull/475))
- show a repeated Kotlin warning once with its places ([#474](https://github.com/nkootstra/tapas/pull/474))
- leave finished checks out of the failed steps of a job log ([#473](https://github.com/nkootstra/tapas/pull/473))
- show paths in a job log from the root of the repository ([#472](https://github.com/nkootstra/tapas/pull/472))
- show the calls of a repeated Python traceback once ([#470](https://github.com/nkootstra/tapas/pull/470))
- leave finished CodeQL queries out of the failed steps of a job log ([#469](https://github.com/nkootstra/tapas/pull/469))
- leave finished Maven work out of the failed steps of a job log ([#468](https://github.com/nkootstra/tapas/pull/468))
- count repeated lines in the failed steps of a job log ([#467](https://github.com/nkootstra/tapas/pull/467))
- leave finished Sphinx documents out of the failed steps of a job log ([#466](https://github.com/nkootstra/tapas/pull/466))
- shorten the Turborepo tasks of a failed step in a job log ([#465](https://github.com/nkootstra/tapas/pull/465))
- leave out which MSBuild node builds which project ([#463](https://github.com/nkootstra/tapas/pull/463))
- show a repeated .NET warning once with its files ([#462](https://github.com/nkootstra/tapas/pull/462))
- count passed Go packages of a failed run ([#461](https://github.com/nkootstra/tapas/pull/461))
- add up the results of passed cargo test runs ([#460](https://github.com/nkootstra/tapas/pull/460))
- leave out Deno's passed tests after a failed test file ([#459](https://github.com/nkootstra/tapas/pull/459))
- show a cargo manifest warning once for all crates ([#458](https://github.com/nkootstra/tapas/pull/458))
- fold long runs of captured pytest log records ([#457](https://github.com/nkootstra/tapas/pull/457))
- leave installed apt packages out of the failed steps of a job log ([#456](https://github.com/nkootstra/tapas/pull/456))
- leave passed Swift tests out of the failed steps of a job log ([#455](https://github.com/nkootstra/tapas/pull/455))
- leave finished Gradle tasks out of the failed steps of a job log ([#454](https://github.com/nkootstra/tapas/pull/454))
- shorten PHPUnit reports ([#453](https://github.com/nkootstra/tapas/pull/453))
- count skipped tests of dotnet's testing platform by reason ([#452](https://github.com/nkootstra/tapas/pull/452))
- shorten compiler messages of dotnet ([#451](https://github.com/nkootstra/tapas/pull/451))
- leave passed Go tests out of the failed steps of a job log ([#450](https://github.com/nkootstra/tapas/pull/450))
- group the output of pnpm -r by script ([#449](https://github.com/nkootstra/tapas/pull/449))
- show a log record once in pytest reports ([#448](https://github.com/nkootstra/tapas/pull/448))
- leave passed tests out of the failed steps of a job log ([#447](https://github.com/nkootstra/tapas/pull/447))
- show only the failed steps when gh cannot name them ([#446](https://github.com/nkootstra/tapas/pull/446))
- wrap commands with ${NAME} and lists such as src/{a,b}.rs ([#445](https://github.com/nkootstra/tapas/pull/445))
- wrap commands after variables, env and time ([#444](https://github.com/nkootstra/tapas/pull/444))
- filter commands that run under timeout ([#443](https://github.com/nkootstra/tapas/pull/443))
- wrap commands that share a call with loops, groups or substitutions ([#442](https://github.com/nkootstra/tapas/pull/442))

### Patch changes

- make the release binary 6% smaller ([#471](https://github.com/nkootstra/tapas/pull/471))
- show a swift error once when two compile stages report it ([#441](https://github.com/nkootstra/tapas/pull/441))
- shorten biome reports that tail cut in the middle ([#440](https://github.com/nkootstra/tapas/pull/440))
- wrap turbo, swift and xcodebuild in agent hooks ([#439](https://github.com/nkootstra/tapas/pull/439))
- group turbo output by task when tail cut its start ([#438](https://github.com/nkootstra/tapas/pull/438))
- remove color codes that gh prints as text in workflow logs ([#437](https://github.com/nkootstra/tapas/pull/437))
- leave a variable set to a command's path alone ([#436](https://github.com/nkootstra/tapas/pull/436))

## [1.0.0](https://github.com/nkootstra/tapas/compare/v0.34.0...v1.0.0) - 2026-12-25

### Major changes

- state what stays compatible from version 1.0 ([#434](https://github.com/nkootstra/tapas/pull/434))

### Minor changes

- shorten every screen of gh run watch ([#432](https://github.com/nkootstra/tapas/pull/432))
- shorten compiler errors in make, ninja and cmake builds ([#427](https://github.com/nkootstra/tapas/pull/427))
- support ansible-playbook ([#426](https://github.com/nkootstra/tapas/pull/426))
- support yamllint, markdownlint, ty, clang and gcc ([#425](https://github.com/nkootstra/tapas/pull/425))
- support Python unittest ([#424](https://github.com/nkootstra/tapas/pull/424))
- shorten terraform apply, destroy, show and init ([#423](https://github.com/nkootstra/tapas/pull/423))
- support flake8, pylint, pyright, oxlint, stylelint and shellcheck ([#422](https://github.com/nkootstra/tapas/pull/422))
- group linter findings by file ([#421](https://github.com/nkootstra/tapas/pull/421))
- shorten CI logs and keep every row in gh output ([#419](https://github.com/nkootstra/tapas/pull/419))
- show when each docker and kubectl log line was written ([#417](https://github.com/nkootstra/tapas/pull/417))
- list more names in find and exact sizes in du ([#415](https://github.com/nkootstra/tapas/pull/415))
- say what git log leaves out and who made a shown commit ([#411](https://github.com/nkootstra/tapas/pull/411))
- drop borders and padding from drawn tables ([#410](https://github.com/nkootstra/tapas/pull/410))
- shorten reports that come with warnings, and more Playwright runs ([#408](https://github.com/nkootstra/tapas/pull/408))
- shorten Python tools started with options ([#403](https://github.com/nkootstra/tapas/pull/403))
- shorten Xcode, Swift and coloured cargo output ([#402](https://github.com/nkootstra/tapas/pull/402))
- shorten test, build and lint reports after tail ([#398](https://github.com/nkootstra/tapas/pull/398))
- shorten test, type and turbo output of package scripts ([#394](https://github.com/nkootstra/tapas/pull/394))
- drop repeated paths in filtered searches and before tail ([#392](https://github.com/nkootstra/tapas/pull/392))
- shorten commands that follow a quoted heredoc ([#391](https://github.com/nkootstra/tapas/pull/391))
- show whole failures from jest, vitest, mocha, node and go tests ([#390](https://github.com/nkootstra/tapas/pull/390))
- shorten more command lists in Claude Code auto mode ([#388](https://github.com/nkootstra/tapas/pull/388))

### Patch changes

- keep text that only resembles install, du or find output ([#431](https://github.com/nkootstra/tapas/pull/431))
- keep stored escape codes, RuboCop errors and wrapped table rows ([#430](https://github.com/nkootstra/tapas/pull/430))
- keep output of parallel Go tests, coverage totals and Gradle warnings ([#429](https://github.com/nkootstra/tapas/pull/429))
- keep curl response headers and sqlite cells ([#420](https://github.com/nkootstra/tapas/pull/420))
- keep warnings and every image in docker build output ([#418](https://github.com/nkootstra/tapas/pull/418))
- keep warnings, skipped tests and printed lines in build output ([#416](https://github.com/nkootstra/tapas/pull/416))
- keep removed and outdated packages in bun and pip output ([#414](https://github.com/nkootstra/tapas/pull/414))
- keep the spacing of printed files, diffs and matches ([#413](https://github.com/nkootstra/tapas/pull/413))
- leave drawn tables alone when shortening shell output ([#409](https://github.com/nkootstra/tapas/pull/409))
- filter git commands that have options before the subcommand ([#407](https://github.com/nkootstra/tapas/pull/407))
- keep paths, line numbers and messages in git output ([#406](https://github.com/nkootstra/tapas/pull/406))
- keep response headers and error lines in curl -v output ([#405](https://github.com/nkootstra/tapas/pull/405))
- keep warnings, retries and printed text in test and lint reports ([#404](https://github.com/nkootstra/tapas/pull/404))
- keep every cell of docker, kubectl, ps, df, lsof and helm tables ([#401](https://github.com/nkootstra/tapas/pull/401))
- keep every package in dependency trees and uv output ([#400](https://github.com/nkootstra/tapas/pull/400))
- keep errors and peer warnings of pnpm installs ([#399](https://github.com/nkootstra/tapas/pull/399))
- keep whole eslint messages and shorten eslint in package scripts ([#397](https://github.com/nkootstra/tapas/pull/397))
- shorten colored biome reports and biome in package scripts ([#396](https://github.com/nkootstra/tapas/pull/396))
- keep printed output, arguments and causes in pytest failures ([#395](https://github.com/nkootstra/tapas/pull/395))
- keep the explanation and every location of tsc errors ([#393](https://github.com/nkootstra/tapas/pull/393))
- read agent history twice as fast in --discover ([#389](https://github.com/nkootstra/tapas/pull/389))
- filter large output up to twice as fast ([#387](https://github.com/nkootstra/tapas/pull/387))
- show the original output when a rewrite saves nothing ([#386](https://github.com/nkootstra/tapas/pull/386))
- show watch and log output about 15 times faster ([#385](https://github.com/nkootstra/tapas/pull/385))

## [0.34.0](https://github.com/nkootstra/tapas/compare/v0.33.0...v0.34.0) - 2026-12-24

### Minor changes

- check that agents still run their hook ([#383](https://github.com/nkootstra/tapas/pull/383))
- show which commands printed the most in agent history ([#382](https://github.com/nkootstra/tapas/pull/382))
- filter output with a small rule file instead of a plugin program ([#378](https://github.com/nkootstra/tapas/pull/378))
- add Cursor setup ([#377](https://github.com/nkootstra/tapas/pull/377))
- add Factory Droid setup ([#376](https://github.com/nkootstra/tapas/pull/376))
- add Copilot CLI setup ([#375](https://github.com/nkootstra/tapas/pull/375))
- add Gemini CLI setup ([#371](https://github.com/nkootstra/tapas/pull/371))

### Patch changes

- set up Claude Code in the folder it reads when CLAUDE_CONFIG_DIR is set ([#381](https://github.com/nkootstra/tapas/pull/381))
- make the binary about a quarter smaller ([#380](https://github.com/nkootstra/tapas/pull/380))
- keep long cargo test reports whole ([#373](https://github.com/nkootstra/tapas/pull/373))
- shorten cargo test output when run through tapas ([#372](https://github.com/nkootstra/tapas/pull/372))
- do not treat git and diff options that run programs as read-only ([#370](https://github.com/nkootstra/tapas/pull/370))
- do not treat tree options that write files as read-only ([#369](https://github.com/nkootstra/tapas/pull/369))

## [0.33.0](https://github.com/nkootstra/tapas/compare/v0.32.0...v0.33.0) - 2026-12-24

### Minor changes

- wrap commands with variables in hooks ([#367](https://github.com/nkootstra/tapas/pull/367))

## [0.32.0](https://github.com/nkootstra/tapas/compare/v0.31.0...v0.32.0) - 2026-12-23

### Minor changes

- wrap commands with wildcards and home paths in hooks ([#363](https://github.com/nkootstra/tapas/pull/363))

### Patch changes

- keep spacing in grep hits that cannot be grouped ([#364](https://github.com/nkootstra/tapas/pull/364))

## [0.31.0](https://github.com/nkootstra/tapas/compare/v0.30.0...v0.31.0) - 2026-12-23

### Minor changes

- drop repeated paths from grep context lines over named files ([#361](https://github.com/nkootstra/tapas/pull/361))

## [0.30.0](https://github.com/nkootstra/tapas/compare/v0.29.0...v0.30.0) - 2026-12-23

### Minor changes

- drop repeated paths from recursive grep context lines ([#359](https://github.com/nkootstra/tapas/pull/359))

## [0.29.0](https://github.com/nkootstra/tapas/compare/v0.28.0...v0.29.0) - 2026-12-23

### Minor changes

- drop repeated paths when a numbered search is piped into head ([#356](https://github.com/nkootstra/tapas/pull/356))
- drop repeated paths from numbered recursive grep output ([#355](https://github.com/nkootstra/tapas/pull/355))

## [0.28.0](https://github.com/nkootstra/tapas/compare/v0.27.0...v0.28.0) - 2026-12-23

### Minor changes

- wrap commands that end in a stderr redirect in Claude and OpenCode hooks ([#353](https://github.com/nkootstra/tapas/pull/353))
- wrap supported commands inside shell lists in Claude and OpenCode hooks ([#352](https://github.com/nkootstra/tapas/pull/352))
- trim count padding in grouped Git stat rows ([#350](https://github.com/nkootstra/tapas/pull/350))

### Patch changes

- limit ambiguous Git stat output to the affected commit ([#351](https://github.com/nkootstra/tapas/pull/351))

## [0.27.0](https://github.com/nkootstra/tapas/compare/v0.26.3...v0.27.0) - 2026-12-21

### Minor changes

- group text paths around binary files in git diff --stat ([#348](https://github.com/nkootstra/tapas/pull/348))
- group repeated directory paths in git diff --stat ([#347](https://github.com/nkootstra/tapas/pull/347))

### Patch changes

- keep filenames and change counts in grouped Git stat reports ([#346](https://github.com/nkootstra/tapas/pull/346))

## [0.26.3](https://github.com/nkootstra/tapas/compare/v0.26.2...v0.26.3) - 2026-12-20

### Patch changes

- verify Git rename and copy paths before compacting ([#344](https://github.com/nkootstra/tapas/pull/344))
- preserve combined Git merge patches and their parent columns ([#343](https://github.com/nkootstra/tapas/pull/343))
- preserve git show patches with custom file prefixes ([#342](https://github.com/nkootstra/tapas/pull/342))
- preserve Git patches with incomplete unified diff hunks ([#341](https://github.com/nkootstra/tapas/pull/341))
- preserve incomplete and detailed Git histories in pipes ([#340](https://github.com/nkootstra/tapas/pull/340))

## [0.26.2](https://github.com/nkootstra/tapas/compare/v0.26.1...v0.26.2) - 2026-12-20

### Patch changes

- preserve git show output for multiple objects ([#338](https://github.com/nkootstra/tapas/pull/338))
- preserve Git histories containing subjectless commits ([#337](https://github.com/nkootstra/tapas/pull/337))
- trim quiet pytest progress when plugins write to stderr ([#336](https://github.com/nkootstra/tapas/pull/336))

## [0.26.1](https://github.com/nkootstra/tapas/compare/v0.26.0...v0.26.1) - 2026-12-20

### Patch changes

- preserve native du block counts in listings and omitted totals ([#333](https://github.com/nkootstra/tapas/pull/333))
- preserve configured Git signature reports in log and show ([#331](https://github.com/nkootstra/tapas/pull/331))
- preserve Git notes, explicit signature checks and history relationships ([#330](https://github.com/nkootstra/tapas/pull/330))
- preserve exact sizes and shorten repeated directories in du -a ([#328](https://github.com/nkootstra/tapas/pull/328))
- preserve requested git log and show details ([#327](https://github.com/nkootstra/tapas/pull/327))
- preserve git log and show output when commit parsing fails ([#326](https://github.com/nkootstra/tapas/pull/326))
- shorten explicit filenames in single-file ripgrep matches ([#325](https://github.com/nkootstra/tapas/pull/325))
- preserve whitespace in large multi-file ripgrep matches ([#323](https://github.com/nkootstra/tapas/pull/323))
- shorten repeated filenames in grouped plain grep results ([#322](https://github.com/nkootstra/tapas/pull/322))
- shorten repeated filenames in large single-file grep output ([#321](https://github.com/nkootstra/tapas/pull/321))
- preserve whitespace in moderate and numbered single-file grep ([#320](https://github.com/nkootstra/tapas/pull/320))
- preserve numbered grep hits when grouping is unavailable ([#318](https://github.com/nkootstra/tapas/pull/318))
- preserve moderate grep matches above the generic filter threshold ([#317](https://github.com/nkootstra/tapas/pull/317))
- shorten repeated paths in grouped numbered grep results ([#316](https://github.com/nkootstra/tapas/pull/316))
- preserve grep output when grouping saves no bytes ([#315](https://github.com/nkootstra/tapas/pull/315))
- preserve ripgrep machine output for combined short flags ([#314](https://github.com/nkootstra/tapas/pull/314))
- preserve ripgrep match text that resembles numbered paths ([#313](https://github.com/nkootstra/tapas/pull/313))
- trim passing progress in mixed quiet pytest reports ([#311](https://github.com/nkootstra/tapas/pull/311))
- preserve requested details in quiet pytest reports ([#310](https://github.com/nkootstra/tapas/pull/310))
- trim passing continuations in wrapped pytest reports ([#309](https://github.com/nkootstra/tapas/pull/309))
- trim passing file rows in pytest reports ([#308](https://github.com/nkootstra/tapas/pull/308))
- preserve pytest plugin output after verbose progress ([#307](https://github.com/nkootstra/tapas/pull/307))
- preserve pytest duration reports on success and failure ([#306](https://github.com/nkootstra/tapas/pull/306))
- preserve stderr while compacting mixed pytest reports ([#305](https://github.com/nkootstra/tapas/pull/305))
- trim verbose pytest passes from reports with skips and warnings ([#304](https://github.com/nkootstra/tapas/pull/304))

## [0.26.0](https://github.com/nkootstra/tapas/compare/v0.25.0...v0.26.0) - 2026-12-19

### Minor changes

- search the newest matching test capture in one command ([#300](https://github.com/nkootstra/tapas/pull/300))

### Patch changes

- show nonzero ignored, measured and filtered counts in Cargo test summaries ([#302](https://github.com/nkootstra/tapas/pull/302))
- keep passing pytest progress out of failure reports ([#301](https://github.com/nkootstra/tapas/pull/301))
- release the capture lock before writing recall output ([#299](https://github.com/nkootstra/tapas/pull/299))

## [0.25.0](https://github.com/nkootstra/tapas/compare/v0.24.3...v0.25.0) - 2026-12-19

### Minor changes

- filter saved test runs by literal output ([#297](https://github.com/nkootstra/tapas/pull/297))
- support pytest --color=no in opt-in test capture ([#295](https://github.com/nkootstra/tapas/pull/295))

### Patch changes

- reserve the child ID until signal forwarding ends ([#296](https://github.com/nkootstra/tapas/pull/296))
- forward termination signals while output is blocked ([#294](https://github.com/nkootstra/tapas/pull/294))

## [0.24.3](https://github.com/nkootstra/tapas/compare/v0.24.2...v0.24.3) - 2026-12-19

### Patch changes

- preserve late test failures before a watch redraw ([#289](https://github.com/nkootstra/tapas/pull/289))
- keep timestamped TypeScript watch rebuilds compact ([#288](https://github.com/nkootstra/tapas/pull/288))

## [0.24.2](https://github.com/nkootstra/tapas/compare/v0.24.1...v0.24.2) - 2026-12-19

### Patch changes

- keep compacting Compose logs after a service exits ([#285](https://github.com/nkootstra/tapas/pull/285))

## [0.24.1](https://github.com/nkootstra/tapas/compare/v0.24.0...v0.24.1) - 2026-12-19

### Patch changes

- keep compacting logs after the Compose attachment banner ([#283](https://github.com/nkootstra/tapas/pull/283))
- preserve carriage-return progress records in Compose streams ([#282](https://github.com/nkootstra/tapas/pull/282))
- preserve requested Docker log metadata in finite output ([#281](https://github.com/nkootstra/tapas/pull/281))
- preserve date-prefixed labels and standalone timestamps in logs ([#280](https://github.com/nkootstra/tapas/pull/280))
- preserve partial lines in live command output ([#278](https://github.com/nkootstra/tapas/pull/278))
- show the first quiet log line sooner in follow mode ([#277](https://github.com/nkootstra/tapas/pull/277))
- preserve diagnostics in colored mixed pytest reports ([#275](https://github.com/nkootstra/tapas/pull/275))

## [0.24.0](https://github.com/nkootstra/tapas/compare/v0.23.0...v0.24.0) - 2026-12-18

### Minor changes

- compact mixed pytest reports while preserving warning details ([#272](https://github.com/nkootstra/tapas/pull/272))

### Patch changes

- preserve package rows and editable paths in pip list ([#271](https://github.com/nkootstra/tapas/pull/271))
- preserve trailing equals signs in pytest diagnostics ([#270](https://github.com/nkootstra/tapas/pull/270))

## [0.23.0](https://github.com/nkootstra/tapas/compare/v0.22.0...v0.23.0) - 2026-12-18

### Minor changes

- compact uv pip list for selected Python environments and excluded editables ([#267](https://github.com/nkootstra/tapas/pull/267))

### Patch changes

- preserve pytest warnings and mixed outcomes instead of reporting a clean pass ([#266](https://github.com/nkootstra/tapas/pull/266))

## [0.22.0](https://github.com/nkootstra/tapas/compare/v0.21.0...v0.22.0) - 2026-12-18

### Minor changes

- summarize docker container stats snapshots and preserve live output ([#264](https://github.com/nkootstra/tapas/pull/264))
- export savings by filter and calendar period in CSV ([#262](https://github.com/nkootstra/tapas/pull/262))
- compact uv pip list tables and preserve editable paths ([#260](https://github.com/nkootstra/tapas/pull/260))
- rank recorded filters by net bytes saved in --stats ([#258](https://github.com/nkootstra/tapas/pull/258))
- rank unwrapped commands by frequency in discovery ([#257](https://github.com/nkootstra/tapas/pull/257))
- show an optional terminal hint for saved test output ([#254](https://github.com/nkootstra/tapas/pull/254))
- search saved test output with bounded excerpts ([#253](https://github.com/nkootstra/tapas/pull/253))

### Patch changes

- include plain uv pip list in discovery rankings ([#261](https://github.com/nkootstra/tapas/pull/261))
- keep healthy test captures visible beside damaged records ([#256](https://github.com/nkootstra/tapas/pull/256))
- give concurrent test captures time to finish writing ([#255](https://github.com/nkootstra/tapas/pull/255))

## [0.21.0](https://github.com/nkootstra/tapas/compare/v0.20.0...v0.21.0) - 2026-12-18

### Minor changes

- recover original test output without rerunning commands ([#251](https://github.com/nkootstra/tapas/pull/251))
- install an offline command discovery report with its catalog ([#248](https://github.com/nkootstra/tapas/pull/248))

### Patch changes

- keep find entries compact with a shared listing renderer ([#250](https://github.com/nkootstra/tapas/pull/250))
- reuse hash set code for counting completed BuildKit steps ([#249](https://github.com/nkootstra/tapas/pull/249))

## [0.20.0](https://github.com/nkootstra/tapas/compare/v0.19.0...v0.20.0) - 2026-12-18

### Minor changes

- select session histories in the usage report ([#244](https://github.com/nkootstra/tapas/pull/244))

## [0.19.0](https://github.com/nkootstra/tapas/compare/v0.18.0...v0.19.0) - 2026-12-18

### Minor changes

- export command and period savings as CSV ([#242](https://github.com/nkootstra/tapas/pull/242))

## [0.18.0](https://github.com/nkootstra/tapas/compare/v0.17.0...v0.18.0) - 2026-12-18

### Minor changes

- group recorded savings by UTC day, week or month ([#240](https://github.com/nkootstra/tapas/pull/240))

## [0.17.0](https://github.com/nkootstra/tapas/compare/v0.16.3...v0.17.0) - 2026-12-18

### Minor changes

- filter recorded savings by UTC date range ([#239](https://github.com/nkootstra/tapas/pull/239))

## [0.16.3](https://github.com/nkootstra/tapas/compare/v0.16.2...v0.16.3) - 2026-12-18

### Patch changes

- trim pytest banners while preserving setup error context ([#235](https://github.com/nkootstra/tapas/pull/235))

## [0.16.2](https://github.com/nkootstra/tapas/compare/v0.16.1...v0.16.2) - 2026-12-18

### Patch changes

- account for output growth in savings totals and command rankings ([#232](https://github.com/nkootstra/tapas/pull/232))

## [0.16.1](https://github.com/nkootstra/tapas/compare/v0.16.0...v0.16.1) - 2026-12-18

### Patch changes

- limit retained pytest locations to failure diagnostics ([#231](https://github.com/nkootstra/tapas/pull/231))

## [0.16.0](https://github.com/nkootstra/tapas/compare/v0.15.15...v0.16.0) - 2026-12-18

### Minor changes

- show the observed UTC window and retention limits in --stats ([#230](https://github.com/nkootstra/tapas/pull/230))

## [0.15.15](https://github.com/nkootstra/tapas/compare/v0.15.14...v0.15.15) - 2026-12-17

### Patch changes

- resolve the wrapped program on PATH before spawning it ([#227](https://github.com/nkootstra/tapas/pull/227))

## [0.15.14](https://github.com/nkootstra/tapas/compare/v0.15.13...v0.15.14) - 2026-12-17

### Patch changes

- back off from 1 ms when waiting for a child whose pipes closed ([#225](https://github.com/nkootstra/tapas/pull/225))

## [0.15.13](https://github.com/nkootstra/tapas/compare/v0.15.12...v0.15.13) - 2026-12-17

### Patch changes

- walk byte pairs with windows in Signals::compute ([#222](https://github.com/nkootstra/tapas/pull/222))

## [0.15.12](https://github.com/nkootstra/tapas/compare/v0.15.11...v0.15.12) - 2026-12-17

### Patch changes

- skip pipe test-tool matchers whose signal is absent ([#220](https://github.com/nkootstra/tapas/pull/220))

## [0.15.11](https://github.com/nkootstra/tapas/compare/v0.15.10...v0.15.11) - 2026-12-17

### Patch changes

- borrow escape-free lines in strip_ansi_csi instead of copying them ([#212](https://github.com/nkootstra/tapas/pull/212))

## [0.15.10](https://github.com/nkootstra/tapas/compare/v0.15.9...v0.15.10) - 2026-12-17

### Patch changes

- search package error markers only when a decision needs them ([#215](https://github.com/nkootstra/tapas/pull/215))

## [0.15.9](https://github.com/nkootstra/tapas/compare/v0.15.8...v0.15.9) - 2026-12-17

### Patch changes

- skip signal positions whose first two bytes begin no needle ([#211](https://github.com/nkootstra/tapas/pull/211))

## [0.15.8](https://github.com/nkootstra/tapas/compare/v0.15.7...v0.15.8) - 2026-12-17

### Patch changes

- check per-line needle lists in one pass instead of one search per needle ([#209](https://github.com/nkootstra/tapas/pull/209))
- stop re-validating find -ls lines after the matcher accepted them ([#208](https://github.com/nkootstra/tapas/pull/208))
- search the whole input before per-line checks in the JS test matchers ([#207](https://github.com/nkootstra/tapas/pull/207))

## [0.15.7](https://github.com/nkootstra/tapas/compare/v0.15.6...v0.15.7) - 2026-12-17

### Patch changes

- find each gh table row's whitespace runs once instead of per field ([#204](https://github.com/nkootstra/tapas/pull/204))

## [0.15.6](https://github.com/nkootstra/tapas/compare/v0.15.5...v0.15.6) - 2026-12-17

### Patch changes

- borrow escape-free lines in the build filters' strip_ansi ([#202](https://github.com/nkootstra/tapas/pull/202))

## [0.15.5](https://github.com/nkootstra/tapas/compare/v0.15.4...v0.15.5) - 2026-12-17

### Patch changes

- stop re-running the npm install matcher inside the package pipe filter ([#199](https://github.com/nkootstra/tapas/pull/199))

## [0.15.4](https://github.com/nkootstra/tapas/compare/v0.15.3...v0.15.4) - 2026-12-17

### Patch changes

- check the second needle byte inline before comparing pipe signals ([#195](https://github.com/nkootstra/tapas/pull/195))

## [0.15.3](https://github.com/nkootstra/tapas/compare/v0.15.2...v0.15.3) - 2026-12-17

### Patch changes

- inline needle byte scoring in substring search ([#193](https://github.com/nkootstra/tapas/pull/193))

## [0.15.2](https://github.com/nkootstra/tapas/compare/v0.15.1...v0.15.2) - 2026-12-17

### Patch changes

- anchor substring search on libc memchr so size-optimized releases scan fast ([#190](https://github.com/nkootstra/tapas/pull/190))

## [0.15.1](https://github.com/nkootstra/tapas/compare/v0.15.0...v0.15.1) - 2026-12-17

### Patch changes

- speed up substring search used by every filter matcher ([#188](https://github.com/nkootstra/tapas/pull/188))

## [0.15.0](https://github.com/nkootstra/tapas/compare/v0.14.0...v0.15.0) - 2026-12-09

### Minor changes

- report recorded output savings with tapas --stats ([#185](https://github.com/nkootstra/tapas/pull/185))

## [0.14.0](https://github.com/nkootstra/tapas/compare/v0.13.0...v0.14.0) - 2026-12-08

### Minor changes

- compact supported tools run through python -m ([#183](https://github.com/nkootstra/tapas/pull/183))

## [0.13.0](https://github.com/nkootstra/tapas/compare/v0.12.1...v0.13.0) - 2026-12-08

### Minor changes

- wrap the command after a leading cd in Claude and OpenCode hooks ([#181](https://github.com/nkootstra/tapas/pull/181))

## [0.12.1](https://github.com/nkootstra/tapas/compare/v0.12.0...v0.12.1) - 2026-12-08

### Patch changes

- refuse write-capable curl and compose options in auto mode ([#178](https://github.com/nkootstra/tapas/pull/178))

## [0.12.0](https://github.com/nkootstra/tapas/compare/v0.11.1...v0.12.0) - 2026-12-08

### Minor changes

- compact biome check, lint, format and ci output ([#175](https://github.com/nkootstra/tapas/pull/175))

### Other changes

- keep signals ignored when the caller ignores them ([#170](https://github.com/nkootstra/tapas/pull/170))
- end quietly with status 141 when the reader closes the pipe ([#174](https://github.com/nkootstra/tapas/pull/174))
- cap the metrics file at 8 MiB by rotating it ([#176](https://github.com/nkootstra/tapas/pull/176))
- show streamed prompts without a trailing newline as they arrive ([#171](https://github.com/nkootstra/tapas/pull/171))
- set up OpenCode when opencode.json contains comments ([#173](https://github.com/nkootstra/tapas/pull/173))
- keep lint warnings and pass unknown ruff and golangci-lint output through ([#168](https://github.com/nkootstra/tapas/pull/168))
- show pending prompts in jest, tsc and log watch streams ([#172](https://github.com/nkootstra/tapas/pull/172))
- read the lowercase npm warn lines of npm 10 and later ([#167](https://github.com/nkootstra/tapas/pull/167))
- keep build errors, panics and data races in go test output ([#166](https://github.com/nkootstra/tapas/pull/166))
- pass eslint -f/-o through and stop reporting failed lint runs as ok ([#161](https://github.com/nkootstra/tapas/pull/161))
- compact JSON output only when it parses as JSON ([#164](https://github.com/nkootstra/tapas/pull/164))
- keep jest and vitest failure locations ([#162](https://github.com/nkootstra/tapas/pull/162))
- exit 127 or 126 when a wrapped command cannot start ([#160](https://github.com/nkootstra/tapas/pull/160))

## [0.11.1](https://github.com/nkootstra/tapas/compare/v0.11.0...v0.11.1) - 2026-12-08

### Patch changes

- keep literal backslashes in double quotes when rewriting Codex commands ([#159](https://github.com/nkootstra/tapas/pull/159))

## [0.11.0](https://github.com/nkootstra/tapas/compare/v0.10.2...v0.11.0) - 2026-11-11

### Minor changes

- record compaction metrics by default for hook-rewritten runs ([#154](https://github.com/nkootstra/tapas/pull/154))

## [0.10.2](https://github.com/nkootstra/tapas/compare/v0.10.1...v0.10.2) - 2026-11-11

### Patch changes

- rewrite only read-only commands in Claude Code auto mode ([#151](https://github.com/nkootstra/tapas/pull/151))

## [0.10.1](https://github.com/nkootstra/tapas/compare/v0.10.0...v0.10.1) - 2026-11-11

### Patch changes

- collapse only consecutive repeats in the generic filter ([#150](https://github.com/nkootstra/tapas/pull/150))

## [0.10.0](https://github.com/nkootstra/tapas/compare/v0.9.1...v0.10.0) - 2026-11-11

### Minor changes

- make file readers byte-exact ([#149](https://github.com/nkootstra/tapas/pull/149))

## [0.9.1](https://github.com/nkootstra/tapas/compare/v0.9.0...v0.9.1) - 2026-10-17

### Patch changes

- leave git unwrapped in Claude Code worktrees ([#147](https://github.com/nkootstra/tapas/pull/147))

## [0.9.0](https://github.com/nkootstra/tapas/compare/v0.8.1...v0.9.0) - 2026-09-26

### Minor changes

- record and report command compaction savings ([#145](https://github.com/nkootstra/tapas/pull/145))

## [0.8.1](https://github.com/nkootstra/tapas/compare/v0.8.0...v0.8.1) - 2026-09-24

### Patch changes

- report the running version in deferred option errors

## [0.8.0](https://github.com/nkootstra/tapas/compare/v0.7.52...v0.8.0) - 2026-09-23

### Minor changes

- support the OpenCode V2 plugin entrypoint ([#140](https://github.com/nkootstra/tapas/pull/140))

## [0.7.52](https://github.com/nkootstra/tapas/compare/v0.7.51...v0.7.52) - 2026-09-23

### Patch changes

- store generic lines in one buffer with offsets ([#138](https://github.com/nkootstra/tapas/pull/138))

## [0.7.51](https://github.com/nkootstra/tapas/compare/v0.7.50...v0.7.51) - 2026-09-23

### Patch changes

- release capture buffers after switching to passthrough ([#136](https://github.com/nkootstra/tapas/pull/136))

## [0.7.50](https://github.com/nkootstra/tapas/compare/v0.7.49...v0.7.50) - 2026-09-23

### Patch changes

- keep pull's changed paths beside the summary ([#133](https://github.com/nkootstra/tapas/pull/133))

## [0.7.49](https://github.com/nkootstra/tapas/compare/v0.7.48...v0.7.49) - 2026-09-23

### Patch changes

- redact multiline env secret values ([#131](https://github.com/nkootstra/tapas/pull/131))

## [0.7.48](https://github.com/nkootstra/tapas/compare/v0.7.47...v0.7.48) - 2026-09-22

### Patch changes

- serialize setup writes and recheck before replacing ([#127](https://github.com/nkootstra/tapas/pull/127))

## [0.7.47](https://github.com/nkootstra/tapas/compare/v0.7.46...v0.7.47) - 2026-09-22

### Patch changes

- allow slower plugin startup ([#128](https://github.com/nkootstra/tapas/pull/128))

## [0.7.46](https://github.com/nkootstra/tapas/compare/v0.7.45...v0.7.46) - 2026-09-22

### Patch changes

- read escaped quotes in the usage report's javascript commands ([#123](https://github.com/nkootstra/tapas/pull/123))

## [0.7.45](https://github.com/nkootstra/tapas/compare/v0.7.44...v0.7.45) - 2026-09-22

### Patch changes

- keep heredoc bodies out of the usage report ([#119](https://github.com/nkootstra/tapas/pull/119))

## [0.7.44](https://github.com/nkootstra/tapas/compare/v0.7.43...v0.7.44) - 2026-09-22

### Patch changes

- retry a text-busy hook self-check exec ([#120](https://github.com/nkootstra/tapas/pull/120))

## [0.7.43](https://github.com/nkootstra/tapas/compare/v0.7.42...v0.7.43) - 2026-09-22

### Patch changes

- enforce the pinned digest for named plugin tests ([#117](https://github.com/nkootstra/tapas/pull/117))

## [0.7.42](https://github.com/nkootstra/tapas/compare/v0.7.41...v0.7.42) - 2026-09-22

### Patch changes

- preserve distinct warnings in the plugin examples ([#115](https://github.com/nkootstra/tapas/pull/115))

## [0.7.41](https://github.com/nkootstra/tapas/compare/v0.7.40...v0.7.41) - 2026-09-22

### Patch changes

- record hook ownership before progress output ([#113](https://github.com/nkootstra/tapas/pull/113))

## [0.7.40](https://github.com/nkootstra/tapas/compare/v0.7.39...v0.7.40) - 2026-09-22

### Patch changes

- reap the owned process group on output errors ([#111](https://github.com/nkootstra/tapas/pull/111))

## [0.7.39](https://github.com/nkootstra/tapas/compare/v0.7.38...v0.7.39) - 2026-09-22

### Patch changes

- resolve the stable release from the latest endpoint ([#109](https://github.com/nkootstra/tapas/pull/109))

## [0.7.38](https://github.com/nkootstra/tapas/compare/v0.7.37...v0.7.38) - 2026-09-22

### Patch changes

- replace the installed binary atomically ([#107](https://github.com/nkootstra/tapas/pull/107))

## [0.7.37](https://github.com/nkootstra/tapas/compare/v0.7.36...v0.7.37) - 2026-09-22

### Patch changes

- bound json nesting depth ([#105](https://github.com/nkootstra/tapas/pull/105))

## [0.7.36](https://github.com/nkootstra/tapas/compare/v0.7.35...v0.7.36) - 2026-09-22

### Patch changes

- preserve rspec errors outside examples ([#103](https://github.com/nkootstra/tapas/pull/103))

## [0.7.35](https://github.com/nkootstra/tapas/compare/v0.7.34...v0.7.35) - 2026-09-22

### Patch changes

- compact every python body in cat output ([#101](https://github.com/nkootstra/tapas/pull/101))

## [0.7.34](https://github.com/nkootstra/tapas/compare/v0.7.33...v0.7.34) - 2026-09-22

### Patch changes

- stop inflating generic repeat counts ([#99](https://github.com/nkootstra/tapas/pull/99))

## [0.7.33](https://github.com/nkootstra/tapas/compare/v0.7.32...v0.7.33) - 2026-09-21

### Patch changes

- keep commit and merge entries past the old line limit ([#97](https://github.com/nkootstra/tapas/pull/97))

## [0.7.32](https://github.com/nkootstra/tapas/compare/v0.7.31...v0.7.32) - 2026-09-21

### Patch changes

- keep npm vulnerability summaries and audit advice ([#95](https://github.com/nkootstra/tapas/pull/95))

## [0.7.31](https://github.com/nkootstra/tapas/compare/v0.7.30...v0.7.31) - 2026-09-21

### Patch changes

- give inherited-terminal children the foreground group ([#93](https://github.com/nkootstra/tapas/pull/93))

## [0.7.30](https://github.com/nkootstra/tapas/compare/v0.7.29...v0.7.30) - 2026-09-21

### Patch changes

- retry text-busy plugin starts ([#91](https://github.com/nkootstra/tapas/pull/91))

## [0.7.29](https://github.com/nkootstra/tapas/compare/v0.7.28...v0.7.29) - 2026-09-21

### Patch changes

- flush retained live output on a deadline ([#89](https://github.com/nkootstra/tapas/pull/89))

## [0.7.28](https://github.com/nkootstra/tapas/compare/v0.7.27...v0.7.28) - 2026-09-20

### Patch changes

- bound plugin I/O joins by the plugin deadline ([#87](https://github.com/nkootstra/tapas/pull/87))

## [0.7.27](https://github.com/nkootstra/tapas/compare/v0.7.26...v0.7.27) - 2026-09-20

### Patch changes

- keep composer solver conflict blocks ([#85](https://github.com/nkootstra/tapas/pull/85))

## [0.7.26](https://github.com/nkootstra/tapas/compare/v0.7.25...v0.7.26) - 2026-09-20

### Patch changes

- keep terraform plan error blocks and block paths ([#82](https://github.com/nkootstra/tapas/pull/82))

## [0.7.25](https://github.com/nkootstra/tapas/compare/v0.7.24...v0.7.25) - 2026-09-20

### Patch changes

- keep pre-commit startup errors and failed hook bodies ([#80](https://github.com/nkootstra/tapas/pull/80))

## [0.7.24](https://github.com/nkootstra/tapas/compare/v0.7.23...v0.7.24) - 2026-09-20

### Patch changes

- keep distinct typescript diagnostics with a shared prefix ([#78](https://github.com/nkootstra/tapas/pull/78))

## [0.7.23](https://github.com/nkootstra/tapas/compare/v0.7.22...v0.7.23) - 2026-09-20

### Patch changes

- keep gh run watch annotations and unknown lines ([#76](https://github.com/nkootstra/tapas/pull/76))

## [0.7.22](https://github.com/nkootstra/tapas/compare/v0.7.21...v0.7.22) - 2026-09-20

### Patch changes

- classify prefixed compose and kubectl logs as streaming ([#74](https://github.com/nkootstra/tapas/pull/74))

## [0.7.21](https://github.com/nkootstra/tapas/compare/v0.7.20...v0.7.21) - 2026-09-20

### Patch changes

- keep git fetch notices and the updates after them ([#72](https://github.com/nkootstra/tapas/pull/72))

## [0.7.20](https://github.com/nkootstra/tapas/compare/v0.7.19...v0.7.20) - 2026-09-20

### Patch changes

- require a curl trace before the pipe curl filter ([#70](https://github.com/nkootstra/tapas/pull/70))

## [0.7.19](https://github.com/nkootstra/tapas/compare/v0.7.18...v0.7.19) - 2026-09-20

### Patch changes

- preserve grouped and configured short git status ([#68](https://github.com/nkootstra/tapas/pull/68))

## [0.7.18](https://github.com/nkootstra/tapas/compare/v0.7.17...v0.7.18) - 2026-09-20

### Patch changes

- require explicit success before claiming tests passed ([#66](https://github.com/nkootstra/tapas/pull/66))

## [0.7.17](https://github.com/nkootstra/tapas/compare/v0.7.16...v0.7.17) - 2026-09-20

### Patch changes

- keep prettier source output ([#64](https://github.com/nkootstra/tapas/pull/64))

## [0.7.16](https://github.com/nkootstra/tapas/compare/v0.7.15...v0.7.16) - 2026-09-20

### Patch changes

- back up opencode predecessors before force removal ([#62](https://github.com/nkootstra/tapas/pull/62))

## [0.7.15](https://github.com/nkootstra/tapas/compare/v0.7.14...v0.7.15) - 2026-09-20

### Patch changes

- preserve settings across executable replacement ([#60](https://github.com/nkootstra/tapas/pull/60))

## [0.7.14](https://github.com/nkootstra/tapas/compare/v0.7.13...v0.7.14) - 2026-09-20

### Patch changes

- reject grouped rg decompression flags ([#58](https://github.com/nkootstra/tapas/pull/58))

## [0.7.13](https://github.com/nkootstra/tapas/compare/v0.7.12...v0.7.13) - 2026-09-20

### Patch changes

- preserve diff hunk lines that resemble file metadata ([#56](https://github.com/nkootstra/tapas/pull/56))

## [0.7.12](https://github.com/nkootstra/tapas/compare/v0.7.11...v0.7.12) - 2026-09-20

### Patch changes

- preserve nextest failure details ([#54](https://github.com/nkootstra/tapas/pull/54))

## [0.7.11](https://github.com/nkootstra/tapas/compare/v0.7.10...v0.7.11) - 2026-09-20

### Patch changes

- preserve ESLint paths with spaces ([#52](https://github.com/nkootstra/tapas/pull/52))

## [0.7.10](https://github.com/nkootstra/tapas/compare/v0.7.9...v0.7.10) - 2026-09-20

### Patch changes

- distinguish duplicate GitHub job names ([#50](https://github.com/nkootstra/tapas/pull/50))

## [0.7.9](https://github.com/nkootstra/tapas/compare/v0.7.8...v0.7.9) - 2026-09-20

### Patch changes

- preserve facts beside Zig summaries ([#48](https://github.com/nkootstra/tapas/pull/48))

## [0.7.8](https://github.com/nkootstra/tapas/compare/v0.7.7...v0.7.8) - 2026-09-20

### Patch changes

- reject overflowing build numbers ([#46](https://github.com/nkootstra/tapas/pull/46))

## [0.7.7](https://github.com/nkootstra/tapas/compare/v0.7.6...v0.7.7) - 2026-09-20

### Patch changes

- preserve commit hook preambles ([#44](https://github.com/nkootstra/tapas/pull/44))

## [0.7.6](https://github.com/nkootstra/tapas/compare/v0.7.5...v0.7.6) - 2026-09-20

### Patch changes

- avoid invented diffstat counts ([#42](https://github.com/nkootstra/tapas/pull/42))

## [0.7.5](https://github.com/nkootstra/tapas/compare/v0.7.4...v0.7.5) - 2026-09-20

### Patch changes

- preserve multiple tree roots ([#40](https://github.com/nkootstra/tapas/pull/40))

## [0.7.4](https://github.com/nkootstra/tapas/compare/v0.7.3...v0.7.4) - 2026-09-19

### Patch changes

- preserve indented uv package changes ([#38](https://github.com/nkootstra/tapas/pull/38))

## [0.7.3](https://github.com/nkootstra/tapas/compare/v0.7.2...v0.7.3) - 2026-09-19

### Patch changes

- reject short AWS table rows without panicking ([#36](https://github.com/nkootstra/tapas/pull/36))

## [0.7.2](https://github.com/nkootstra/tapas/compare/v0.7.1...v0.7.2) - 2026-09-19

### Patch changes

- preserve verbose remote branch details ([#34](https://github.com/nkootstra/tapas/pull/34))

## [0.7.1](https://github.com/nkootstra/tapas/compare/v0.7.0...v0.7.1) - 2026-09-19

### Patch changes

- mark clean working tree in git status output ([#26](https://github.com/nkootstra/tapas/pull/26))

## [0.7.0](https://github.com/nkootstra/tapas/compare/v0.6.0...v0.7.0) - 2026-08-16

### Minor changes

- add trusted process filter plugins ([#24](https://github.com/nkootstra/tapas/pull/24))

## [0.6.0](https://github.com/nkootstra/tapas/compare/v0.5.0...v0.6.0) - 2026-08-14

### Minor changes

- automate trusted release pull request merges ([#21](https://github.com/nkootstra/tapas/pull/21))

### Patch changes

- repair release automation ([#22](https://github.com/nkootstra/tapas/pull/22))

## [0.5.0](https://github.com/nkootstra/tapas/compare/v0.4.0...v0.5.0) - 2026-08-13

### Minor changes

- expand shape-aware command coverage ([#19](https://github.com/nkootstra/tapas/pull/19))

### Patch changes

- allow release tags across workflow changes ([#18](https://github.com/nkootstra/tapas/pull/18))
- skip preparation when the release is already prepared ([#17](https://github.com/nkootstra/tapas/pull/17))

## [0.4.0](https://github.com/nkootstra/tapas/compare/v0.3.0...v0.4.0) - 2026-08-11

### Added

- *(catalog)* expand default CLI support ([#12](https://github.com/nkootstra/tapas/pull/12))

### Minor changes

- automate signed release preparation and publishing ([#13](https://github.com/nkootstra/tapas/pull/13))

### Performance

- apply internal optimalizations ([#9](https://github.com/nkootstra/tapas/pull/9))

## [0.3.0] - 2026-08-05

### Added

- Established the maintained Tapas Rust release line with signed, checksummed binaries.
