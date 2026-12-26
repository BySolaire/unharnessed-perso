//! GitHub through `gh`, with the account the user signed in with there. This app
//! never sees its token.
use super::repo::{Out, finish, reason};
use crate::{cli, pill, sys};
use serde_json::Value;
use std::{path::PathBuf, sync::Mutex, time::Duration};

const LIMIT: Duration = Duration::from_secs(45);
pub fn binary() -> Option<PathBuf> {
    static FOUND: std::sync::LazyLock<Option<PathBuf>> = std::sync::LazyLock::new(|| {
        let name = if sys::WINDOWS { "gh.exe" } else { "gh" };
        std::env::split_paths(&cli::search_path())
            .filter(|p| p.is_absolute())
            .map(|p| p.join(name))
            .find(|p| p.is_file())
    });
    FOUND.clone()
}
fn gh(args: &[&str], input: Option<String>) -> Result<String, String> {
    let mut c = sys::command(binary().ok_or("GitHub CLI (gh) absent")?);
    c.args(args)
        .current_dir(std::env::temp_dir())
        .env("PATH", cli::search_path())
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1");
    let o = finish(c, input.map(String::into_bytes), LIMIT)?;
    if o.code == 0 {
        Ok(o.text)
    } else {
        Err(plain(&o))
    }
}
fn plain(o: &Out) -> String {
    let text = reason(o);
    let text = text.strip_prefix("GraphQL: ").unwrap_or(&text);
    match text.rsplit_once(" (") {
        Some((start, end)) if end.ends_with(')') => start.to_owned(),
        _ => text.to_owned(),
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Method {
    #[default]
    Merge,
    Squash,
    Rebase,
}
impl Method {
    fn flag(self) -> &'static str {
        match self {
            Self::Merge => "--merge",
            Self::Squash => "--squash",
            Self::Rebase => "--rebase",
        }
    }
    pub fn text(self) -> &'static str {
        match self {
            Self::Merge => "avec un commit de fusion",
            Self::Squash => "en un seul commit",
            Self::Rebase => "commit par commit",
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    pub base: String,
    pub method: Method,
    /// This account can push a branch here.
    pub writes: bool,
}
fn parse_repo(v: &Value) -> Option<Repo> {
    let wanted = match v["viewerDefaultMergeMethod"].as_str() {
        Some("SQUASH") => Method::Squash,
        Some("REBASE") => Method::Rebase,
        _ => Method::Merge,
    };
    let allowed = [
        (Method::Merge, "mergeCommitAllowed"),
        (Method::Squash, "squashMergeAllowed"),
        (Method::Rebase, "rebaseMergeAllowed"),
    ];
    let open = |m: Method| allowed.iter().any(|(x, k)| *x == m && v[*k] == true);
    let method = if open(wanted) {
        wanted
    } else {
        allowed.iter().find(|(_, k)| v[*k] == true)?.0
    };
    Some(Repo {
        base: v["defaultBranchRef"]["name"].as_str()?.into(),
        method,
        // A copy of someone else's project sends its pull requests there: that
        // is not handled here.
        writes: v["isFork"] != true
            && matches!(
                v["viewerPermission"].as_str(),
                Some("ADMIN" | "MAINTAIN" | "WRITE")
            ),
    })
}
type Known = Vec<(String, u64, Option<Repo>)>;
/// Asked once for each project; again after a while when it failed.
pub fn repo(slug: &str) -> Option<Repo> {
    static KNOWN: Mutex<Known> = Mutex::new(vec![]);
    let now = pill::now();
    if let Ok(known) = KNOWN.lock()
        && let Some((_, at, r)) = known.iter().find(|(s, ..)| s == slug)
        && now < at + if r.is_some() { 3600 } else { 600 }
    {
        return r.clone();
    }
    let fields = "defaultBranchRef,isFork,viewerPermission,viewerDefaultMergeMethod,mergeCommitAllowed,squashMergeAllowed,rebaseMergeAllowed";
    let text = gh(&["repo", "view", slug, "--json", fields], None).ok();
    let found = text
        .and_then(|t| serde_json::from_str(&t).ok())
        .and_then(|v| parse_repo(&v));
    if let Ok(mut known) = KNOWN.lock() {
        known.retain(|(s, ..)| s != slug);
        known.push((slug.into(), now, found.clone()))
    }
    found
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fate {
    #[default]
    Open,
    Merged,
    Closed,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Verdict {
    #[default]
    Waiting,
    Passed,
    Failed,
    Skipped,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check {
    pub name: String,
    pub verdict: Verdict,
    pub seconds: Option<u64>,
    pub url: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pull {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub fate: Fate,
    pub draft: bool,
    pub base: String,
    pub branch: String,
    /// The last commit GitHub knows of.
    pub head: String,
    /// The commit of the base that holds it, once merged.
    pub merged: Option<String>,
    pub checks: Vec<Check>,
    /// GitHub itself sees conflicts, or is still working it out.
    pub dirty: bool,
    pub unsure: bool,
    /// A rule of the project is not met yet, such as a review.
    pub blocked: Option<&'static str>,
}
impl Pull {
    pub fn count(&self, v: Verdict) -> usize {
        self.checks.iter().filter(|c| c.verdict == v).count()
    }
}
fn parse_check(v: &Value) -> Option<Check> {
    let text = |k: &str| v[k].as_str().unwrap_or_default();
    let verdict = |word: &str| match word {
        "SUCCESS" => Verdict::Passed,
        "SKIPPED" | "NEUTRAL" => Verdict::Skipped,
        "" | "PENDING" | "EXPECTED" => Verdict::Waiting,
        _ => Verdict::Failed,
    };
    // Two kinds: a run of GitHub Actions, or a status sent by a service.
    let (name, state, url) = if v["__typename"] == "StatusContext" {
        (text("context"), verdict(text("state")), text("targetUrl"))
    } else {
        let done = text("status") == "COMPLETED";
        let word = if done { text("conclusion") } else { "" };
        (text("name"), verdict(word), text("detailsUrl"))
    };
    let time = |k: &str| pill::iso(text(k));
    let seconds = time("startedAt")
        .zip(time("completedAt"))
        .and_then(|(a, b)| b.checked_sub(a));
    (!name.is_empty()).then(|| Check {
        name: name.chars().take(60).collect(),
        verdict: state,
        seconds: seconds.filter(|_| state != Verdict::Waiting),
        url: if url.starts_with("https://") {
            url.into()
        } else {
            String::new()
        },
    })
}
fn parse(v: &Value) -> Option<Pull> {
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let list = v["statusCheckRollup"].as_array().into_iter().flatten();
    let mut checks: Vec<Check> = vec![];
    for c in list.filter_map(parse_check) {
        // The same check can be listed for an older run: the last one counts.
        checks.retain(|o| o.name != c.name);
        checks.push(c)
    }
    let state = v["mergeStateStatus"].as_str();
    Some(Pull {
        number: v["number"].as_u64()?,
        title: text("title"),
        url: Some(text("url")).filter(|u| u.starts_with("https://"))?,
        fate: match v["state"].as_str()? {
            "MERGED" => Fate::Merged,
            "CLOSED" => Fate::Closed,
            _ => Fate::Open,
        },
        draft: v["isDraft"] == true,
        base: text("baseRefName"),
        branch: text("headRefName"),
        head: text("headRefOid"),
        merged: v["mergeCommit"]["oid"]
            .as_str()
            .filter(|s| s.len() >= 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned),
        dirty: v["mergeable"] == "CONFLICTING",
        unsure: v["mergeable"] == "UNKNOWN",
        blocked: match (v["reviewDecision"].as_str(), state) {
            (Some("CHANGES_REQUESTED"), _) => Some("Modifications demandées"),
            (Some("REVIEW_REQUIRED"), _) => Some("Relecture attendue"),
            (_, Some("BLOCKED")) => Some("Bloquée par une règle du projet"),
            _ => None,
        },
        checks,
    })
}
const FIELDS: &str = "number,title,state,url,isDraft,mergeable,mergeStateStatus,reviewDecision,headRefOid,headRefName,baseRefName,mergeCommit,statusCheckRollup";
/// By number, or the last one of a branch. `Ok(None)`: there is none.
pub fn pull(slug: &str, which: &str) -> Result<Option<Pull>, String> {
    if which.parse::<u64>().is_ok() {
        let text = gh(&["pr", "view", which, "-R", slug, "--json", FIELDS], None)?;
        let v = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        return Ok(parse(&v));
    }
    // A list never takes a branch for a number, nor fails when it is empty.
    let args = [
        "pr", "list", "-R", slug, "--head", which, "--state", "all", "-L", "1", "--json", FIELDS,
    ];
    let v: Value = serde_json::from_str(&gh(&args, None)?).map_err(|e| e.to_string())?;
    Ok(v.get(0).and_then(parse))
}
pub fn create(
    slug: &str,
    base: &str,
    branch: &str,
    title: &str,
    body: &str,
) -> Result<u64, String> {
    let args = [
        "pr",
        "create",
        "-R",
        slug,
        "--base",
        base,
        "--head",
        branch,
        "--title",
        title,
        "--body-file",
        "-",
    ];
    let text = gh(&args, Some(body.into()))?;
    let url = text.lines().rev().find(|l| l.contains("/pull/"));
    url.and_then(|u| u.trim().rsplit('/').next()?.parse().ok())
        .ok_or_else(|| "Pull request ouverte, mais son numéro est illisible".into())
}
/// Only what was on screen: GitHub refuses if the branch has moved since.
pub fn merge(slug: &str, p: &Pull, method: Method) -> Result<(), String> {
    let number = p.number.to_string();
    let args = [
        "pr",
        "merge",
        &number,
        "-R",
        slug,
        method.flag(),
        "--match-head-commit",
        &p.head,
    ];
    gh(&args, None).map(|_| ())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn a_method_the_project_allows() {
        let v = |default: &str, squash: bool, access: &str| {
            json!({"defaultBranchRef":{"name":"main"},"isFork":false,"viewerPermission":access,
                "viewerDefaultMergeMethod":default,"mergeCommitAllowed":false,
                "squashMergeAllowed":squash,"rebaseMergeAllowed":true})
        };
        let r = parse_repo(&v("SQUASH", true, "WRITE")).unwrap();
        assert_eq!((r.method, r.writes), (Method::Squash, true));
        let r = parse_repo(&v("MERGE", false, "READ")).unwrap();
        assert_eq!((r.method, r.writes), (Method::Rebase, false));
    }
    #[test]
    fn checks_of_both_kinds_and_the_last_run_only() {
        let run = |name: &str, status: &str, end: &str| {
            json!({"__typename":"CheckRun","name":name,"status":status,"conclusion":end,
                "startedAt":"2026-12-22T21:16:44Z","completedAt":"2026-12-22T21:17:22Z","detailsUrl":"https://x"})
        };
        let v = json!({"number":440,"title":"T","state":"OPEN","url":"https://github.com/a/b/pull/440",
            "mergeable":"CONFLICTING","mergeStateStatus":"DIRTY","reviewDecision":"","headRefOid":"abc",
            "statusCheckRollup":[run("tests","COMPLETED","FAILURE"),run("tests","COMPLETED","SUCCESS"),
                run("lint","IN_PROGRESS",""),
                {"__typename":"StatusContext","context":"preview","state":"FAILURE","targetUrl":"javascript:x"}]});
        let p = parse(&v).unwrap();
        assert!(p.dirty && p.blocked.is_none() && p.fate == Fate::Open);
        assert_eq!(p.checks.len(), 3);
        assert_eq!(
            (p.checks[0].verdict, p.checks[0].seconds),
            (Verdict::Passed, Some(38))
        );
        assert_eq!(
            (p.checks[1].verdict, p.checks[1].seconds),
            (Verdict::Waiting, None)
        );
        assert_eq!(
            (p.checks[2].verdict, p.checks[2].url.as_str()),
            (Verdict::Failed, "")
        );
        assert!(parse(&json!({"number":1,"state":"OPEN","url":"http://x"})).is_none());
    }
    #[test]
    fn github_errors_are_readable() {
        let o = Out {
            code: 1,
            text: String::new(),
            error: "GraphQL: No commits between main and feat/x (createPullRequest)\n".into(),
        };
        assert_eq!(plain(&o), "No commits between main and feat/x");
    }
}
