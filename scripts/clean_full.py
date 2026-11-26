"""Preserve existing viewer directories during a full Cargo clean."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def workspace_path(repo, path):
    path = Path(os.path.abspath(path))
    if path == repo or repo not in path.parents:
        raise ValueError(f"Full clean must stay inside the workspace: {path}")
    for part in (path, *path.parents):
        if part == repo:
            break
        if part.is_symlink():
            raise ValueError(f"Full clean cannot use symbolic-link paths: {part}")
    return path


def state_directories(root):
    if not root.exists():
        return
    for path in root.iterdir():
        if path.is_symlink():
            raise ValueError(f"Full clean cannot use symbolic-link paths: {path}")
        if path.is_dir():
            if path.name in ("data", "logs"):
                yield path
            else:
                yield from state_directories(path)


def clean():
    repo = Path.cwd()
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
    ))
    target = workspace_path(repo, metadata["target_directory"])
    build = workspace_path(repo, metadata.get("build_directory", target))
    roots = [target] if target == build else [target, build]
    backup_root = workspace_path(repo, repo / ".build-preserve")

    markers = {}
    for root in roots:
        if root == backup_root or root in backup_root.parents or backup_root in root.parents:
            raise ValueError(f"Cargo directory overlaps the preservation directory: {root}")
        marker = workspace_path(repo, root / "CACHEDIR.TAG")
        if marker.is_file():
            markers[marker] = marker.read_bytes()
        elif root != repo / "target" and root.exists() and any(root.iterdir()):
            raise ValueError(f"Custom Cargo directory has no CACHEDIR.TAG: {root}")

    sources = [
        source
        for root in roots if not any(other in root.parents for other in roots)
        for source in state_directories(root)
    ]
    backup = None
    moved = []
    restore_failed = False
    try:
        if sources:
            backup_root.mkdir(exist_ok=True)
            backup = Path(tempfile.mkdtemp(dir=backup_root))
            for source in sources:
                saved = backup / source.relative_to(repo)
                saved.parent.mkdir(parents=True, exist_ok=True)
                moved.append((source, saved))
                source.rename(saved)
        result = subprocess.run(["cargo", "clean", "--locked", "--target-dir", str(target)])
    finally:
        for source, saved in moved:
            if not saved.exists():
                continue
            try:
                workspace_path(repo, source)
                if source.exists():
                    raise FileExistsError(f"Restore destination already exists: {source}")
                source.parent.mkdir(parents=True, exist_ok=True)
                saved.rename(source)
            except (OSError, ValueError) as error:
                print(error, file=sys.stderr)
                restore_failed = True
        if backup is not None:
            if restore_failed:
                print(f"Preserved files remain in: {backup}", file=sys.stderr)
            else:
                shutil.rmtree(backup)
        for marker, contents in markers.items():
            if marker.parent.is_dir():
                workspace_path(repo, marker)
                try:
                    with marker.open("xb") as output:
                        output.write(contents)
                except FileExistsError:
                    pass
    return 1 if restore_failed else result.returncode


if __name__ == "__main__":
    try:
        sys.exit(clean())
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode)
    except (OSError, ValueError) as error:
        sys.exit(str(error))
    except KeyboardInterrupt:
        sys.exit(130)
