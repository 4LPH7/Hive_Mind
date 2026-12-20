# Private dependencies

Use Git, Python 3.10+, Node 22.12+ and pnpm 10. In an empty ~/.local/share/untangle directory run the following commands. For a partial installation, only restore missing components. Keep existing checkouts intact and inspect unexpected versions before running them.

```sh
git clone https://github.com/caldoai/skills.git caldo
git -C caldo checkout --detach d5b68dace378219890d821adb3685538e2c69b04
git clone https://github.com/KnowifyLab/Understand-Anything.git Understand-Anything
git -C Understand-Anything checkout --detach a8e7295a024648a918c4b6da1e3baed26c7d1a77
npm install --prefix . --no-audit --no-fund @colbymchenry/codegraph@1.6.7
pnpm --dir Understand-Anything/understand-anything-plugin install --frozen-lockfile
npm --prefix Understand-Anything/understand-anything-plugin/packages/core run build
```

Run `python -B "<this skill directory>/scripts/smoke.py"` to test a disposable Python project. The test uses a fixture for the model-generated semantic graph. No agent configuration or CodeGraph server is required.

Upstream sources include [Caldo](https://github.com/caldoai/skills), [Understand Anything](https://github.com/KnowifyLab/Understand-Anything), and [CodeGraph](https://github.com/colbymchenry/codegraph).
