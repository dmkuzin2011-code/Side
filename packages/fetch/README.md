# fetch

Download files and folders from URLs, GitHub and GitLab without git, written in `.side`.

Uses `curl` (bundled with Windows 10+, Linux and macOS) for the actual transfers, so no git repository is cloned and only the requested files are downloaded.

## Install

```sh
side pkg add fetch ./packages/fetch
```

Or from GitHub without cloning:

```sh
side pkg add fetch https://github.com/dmkuzin2011-code/Side/tree/main/packages/fetch
```

`#include super::fetch` then loads the module from `.venv/`.

## Usage

```side
#include super::fetch

set result = fetch_url("https://example.com/data.txt", "downloads/data.txt");
if [ result.is_err() ] {
    print($result.err().unwrap_or("download failed"));
}

fetch_github_file("owner", "repo", "src/main.side", "vendor/main.side");

fetch_github_tree("owner", "repo", "packages/json", "vendor", "main");

fetch_gitlab_tree("group/repo", "libs", "vendor");
```

## API

| Function | Returns | Description |
| --- | --- | --- |
| `fetch_url(url, dest)` | `Result` | Downloads one URL into `dest`, creating parent folders (`Ok(dest)` or `Err(message)`). |
| `fetch_text(url)` | `Result` | Fetches a text URL and returns its body as `Ok(string)`. |
| `fetch_github_file(owner, repo, path, dest[, ref])` | `Result` | Downloads one file from `raw.githubusercontent.com`; `ref` defaults to `HEAD`. |
| `fetch_github_tree(owner, repo, path, dest[, ref])` | `Result` | Recursively walks a GitHub folder via the Contents API and downloads every file under `dest` using repository-relative paths. An empty `path` downloads the whole repository. |
| `fetch_gitlab_file(project, path, dest[, ref])` | `Result` | Downloads one file from a GitLab project (`project` is `group/repo`). |
| `fetch_gitlab_tree(project, path, dest[, ref])` | `Result` | Recursively walks a GitLab folder via the Repository Tree API (paginated) and downloads every blob under `dest`. |

### Notes

- GitHub's unauthenticated API allows 60 requests per hour; for large trees set `GITHUB_TOKEN` in the environment and use `curl` directly or wait for the limit to reset.
- Pass `ref` (branch, tag or commit) to pin a specific revision.
- `dest` paths are created automatically (`curl --create-dirs`).
