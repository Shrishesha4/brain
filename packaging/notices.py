"""Prints the licences of everything that ends up inside the released programs."""
import glob, json, os, subprocess, sys

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "aarch64-apple-darwin"], cwd=root))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Follow normal dependencies only: build tools and test helpers aren't in the programs.
used, todo = set(), [i for i, p in packages.items() if p["name"] in ("brain", "brain-app")]
while todo:
    i = todo.pop()
    if i not in used:
        used.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

found = []  # name, version, licence, where, folder
for i in used:
    p = packages[i]
    if p["source"]:
        found.append((p["name"], p["version"], p["license"], p["repository"] or f"https://crates.io/crates/{p['name']}", os.path.dirname(p["manifest_path"])))
for name in ("@tauri-apps/api", "devalue", "dompurify", "esm-env", "marked", "svelte"):
    folders = glob.glob(f"{root}/app/node_modules/.pnpm/*/node_modules/{name}/package.json")
    if not folders:
        sys.exit(f"{name} isn't installed")
    p = json.load(open(folders[0]))
    where = p.get("repository", "")
    where = where.get("url", "") if isinstance(where, dict) else where
    found.append((p["name"], p["version"], p["license"], where.replace("git+", "", 1), os.path.dirname(folders[0])))
found.sort(key=lambda f: f[0].lower())

texts = {}  # licence text -> who uses it
missing = []
for name, version, _, _, folder in found:
    files = sorted(f for f in glob.glob(folder + "/*") if os.path.isfile(f) and os.path.basename(f).lower().startswith(("licen", "copying", "notice", "unlicense", "copyright")))
    if not files:
        missing.append(f"{name} {version}")
    for f in files:
        texts.setdefault(open(f, encoding="utf-8", errors="replace").read().strip(), []).append(f"{name} {version}")

print("Brain is made with the software below. Each part keeps its own licence.")
print("SQLite, which is also inside, is in the public domain.\n")
for name, version, licence, where, _ in found:
    print(f"{name} {version}\n    {licence}\n    {where}")
if missing:
    print("\nThese are published without a licence file. Their licence is the one named above:\n    " + ", ".join(missing))
for text, users in sorted(texts.items(), key=lambda t: t[1]):
    print("\n" + "=" * 100 + "\n" + ", ".join(sorted(set(users))) + "\n" + "=" * 100 + "\n\n" + text)
