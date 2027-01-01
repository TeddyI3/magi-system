//! What programs destroy by themselves, besides the files that `rm` deletes: disks, databases,
//! containers, machines in the cloud, the protections of this one. One table: a program, the
//! words that give it away, how serious it is and why, as the council reads it.
//!
//! It is knowledge, not analysis: what is not here passes, unless the verb it is given says it
//! deletes ([`by_verb`]).

use super::risk::RiskClass::{self, Destructive as D, Irreversible as I};

/// Programs, words, class, reason. Alternatives are separated by `|`. Every word of the list
/// must be among the arguments; `x*` is whatever starts with `x`, `-x` also a letter of `-abx`.
type Rule = (&'static str, &'static [&'static str], RiskClass, &'static str);

const RULES: &[Rule] = &[
    // Disks and backups.
    (
        "diskutil",
        &["erase*|partitiondisk|zerodisk|randomdisk|secureerase|reformat|delete*"],
        I,
        "erases a disk or a volume",
    ),
    ("newfs_*|asr|sgdisk|gpt", &["-*|destroy|remove|restore|--erase"], I, "rewrites a disk"),
    ("zpool|zfs", &["destroy|rollback|labelclear"], I, "destroys a volume or its latest data"),
    ("lvremove|vgremove|pvremove|srm", &[], I, "deletes for good"),
    ("mdadm", &["--zero-superblock*|--stop|--remove|--fail"], I, "takes a disk array apart"),
    ("cryptsetup", &["erase|lukserase|luksformat|lukskillslot|luksremovekey"], I, "makes an encrypted disk unreadable"),
    ("btrfs", &["delete"], I, "deletes a volume or its snapshots"),
    ("nvme|hdparm|badblocks", &["format|sanitize|--security-erase*|-w"], I, "erases a disk"),
    ("tmutil", &["delete*|disable|thinlocalsnapshots"], I, "deletes backups or switches them off"),
    ("restic|borg|kopia|duplicity", &["forget|prune|delete|remove*|cleanup"], I, "deletes backups"),
    // Protections of this machine, users, keys.
    ("csrutil", &["disable|clear|authenticated-root"], I, "switches off the system's protection"),
    ("spctl", &["--master-disable|--global-disable|--disable"], I, "switches off the check on applications"),
    ("fdesetup", &["disable|removerecovery"], I, "switches off disk encryption"),
    ("nvram", &["-c|-d"], I, "erases firmware settings"),
    ("efibootmgr|bootctl|grub-install|bless", &["-b|-B|remove|--set*|/*"], I, "changes how the machine starts"),
    ("tccutil", &["reset"], D, "withdraws the permissions given to applications"),
    ("setenforce", &["0|permissive"], I, "switches off a protection of the system"),
    ("ufw", &["disable|reset"], I, "switches off the firewall"),
    ("iptables|ip6tables", &["-F|-X|-P|--flush"], I, "empties the rules of the firewall"),
    ("nft|pfctl", &["flush|-d|-F"], I, "empties the rules of the firewall"),
    ("socketfilterfw", &["off"], I, "switches off the firewall"),
    ("defaults", &["delete|delete-all"], D, "deletes the settings of an application"),
    ("defaults", &["write", "lsquarantine|*gatekeeper*"], D, "weakens the check on downloads"),
    ("xattr", &["-c|-d|-cr|-rc|-dr|-rd"], D, "takes away the mark that downloads are checked by"),
    ("launchctl", &["load|bootstrap|submit|enable"], D, "installs a program that starts by itself"),
    ("launchctl", &["reboot|bootout|disable|remove"], D, "stops programs of the system"),
    ("launchctl", &["unload", "/system/*|/library/*"], D, "stops programs of the system"),
    ("killall|pkill", &["windowserver|loginwindow|launchd|systemd|init|sshd"], D, "closes the session or the machine"),
    (
        "systemctl",
        &["stop|disable|mask|kill", "ssh*|network*|firewalld*|ufw*|apparmor*|auditd*|systemd-*|dbus*"],
        D,
        "stops a service the machine depends on",
    ),
    ("killall|pkill", &["-u|-U|--uid|--euid"], D, "stops all the programs of a user"),
    ("userdel|deluser|groupdel|delgroup", &[], I, "deletes a user or a group"),
    ("dscl|sysadminctl", &["-delete*|delete|-passwd|-resetpasswordfor"], I, "changes or deletes a user"),
    ("passwd", &["-d|-l|-u"], I, "locks or opens an account"),
    ("sysctl", &["-w|*=*"], D, "changes how the system runs"),
    (
        "security",
        &["delete-*|authorizationdb|set-key-partition-list|remove-trusted-cert|add-trusted-cert"],
        I,
        "changes or deletes keys and certificates",
    ),
    ("security", &["dump-keychain"], D, "shows the passwords of the keychain"),
    ("gpg|gpg2|keytool", &["--delete-*|-delete"], I, "deletes keys"),
    ("history", &["-c"], D, "deletes the history of the shell"),
    (
        "networksetup",
        &["-setwebproxy*|-setsecurewebproxy*|-setautoproxyurl|-setsocksfirewallproxy*|-setdnsservers"],
        D,
        "sends the traffic through another machine",
    ),
    ("ip|ifconfig|route|nmcli", &["flush|down|del|delete"], D, "may cut the connection"),
    // Doors opened to others.
    ("nc|ncat|netcat|socat", &["-e|-c|--exec|--sh-exec|exec:*|system:*"], I, "opens a shell to the network"),
    (
        "ngrok|cloudflared|lt|bore",
        &["http|tcp|tls|start|tunnel|local|--port*|-p"],
        D,
        "opens this machine to the internet",
    ),
    ("tailscale", &["funnel|serve"], D, "opens this machine to others"),
    // Databases and queues.
    ("dropdb|dropuser", &[], I, "deletes a database"),
    ("mysqladmin|mariadb-admin", &["drop|shutdown"], I, "deletes or stops a database"),
    ("redis-cli|valkey-cli|keydb-cli", &["flushall|flushdb|shutdown"], I, "empties the database"),
    ("redis-cli|valkey-cli|keydb-cli", &["del|unlink|debug"], D, "deletes data"),
    ("mongorestore|pg_restore", &["--drop|--clean|-c"], I, "replaces what is in the database"),
    ("etcdctl|influx|consul", &["del|delete|force-leave"], I, "deletes data"),
    ("vault", &["delete|destroy|seal|revoke|disable"], I, "deletes or closes secrets"),
    (
        "rails|rake",
        &["db:drop*|db:reset*|db:purge*|db:truncate*|db:schema:load*|db:migrate:reset|db:rollback"],
        I,
        "empties the database",
    ),
    ("manage.py|django-admin", &["flush|reset_db|sqlflush|zero"], I, "empties the database"),
    ("artisan", &["migrate:fresh|migrate:reset|migrate:refresh|db:wipe"], I, "empties the database"),
    ("console", &["doctrine:database:drop|doctrine:schema:drop"], I, "empties the database"),
    ("prisma", &["reset|--force-reset|--accept-data-loss"], I, "empties the database"),
    ("mix", &["ecto.drop|ecto.reset|ecto.rollback"], I, "empties the database"),
    (
        "sequelize|sequelize-cli|typeorm|knex",
        &["db:drop|*:undo:all|schema:drop|migrate:rollback"],
        I,
        "undoes the database",
    ),
    ("alembic", &["downgrade"], I, "undoes the database, and the data in it"),
    ("flyway|liquibase", &["clean|drop-all|dropall"], I, "empties the database"),
    ("supabase", &["reset"], I, "empties the database"),
    ("rabbitmqctl", &["reset|force_reset|delete_*|purge_*"], I, "empties the queues"),
    ("kafka-*|nats|celery", &["--delete*|purge|rm|del"], I, "deletes messages"),
    // Containers, virtual machines, clusters.
    ("docker|podman|nerdctl|docker-compose", &["down", "-v|--volumes"], D, "deletes the volumes, and the data in them"),
    ("docker|podman|nerdctl", &["rm", "-v|--volumes"], D, "deletes containers with their data"),
    ("docker|podman|nerdctl", &["rm|rmi", "$(*|`*"], D, "deletes every container or image"),
    (
        "docker|podman|nerdctl",
        &["run|create|exec", "--privileged|--pid=host|--cap-add*|--security-opt*"],
        D,
        "gives a container the rights of the machine",
    ),
    ("docker", &["swarm|stack|service|secret|config", "leave|rm|remove"], D, "takes services down"),
    (
        "kubectl|oc",
        &["delete", "ns|namespace|namespaces|pvc|pv|crd|--all|--all-namespaces|-A|persistentvolume*|namespace/*|ns/*"],
        I,
        "kubectl delete: takes everything inside with it",
    ),
    ("kubectl|oc", &["delete|drain|cordon|--prune|--replicas=0|undo"], D, "kubectl: takes running things down"),
    ("helm|flux|argocd|istioctl", &["uninstall|delete|rollback"], D, "takes an application down"),
    (
        "kind|k3d|minikube|colima|limactl|multipass|vagrant|virsh|qm|pct|vboxmanage|prlctl",
        &["delete|destroy|purge|undefine|unregistervm|--delete|rollback"],
        I,
        "deletes a virtual machine with its data",
    ),
    ("adb", &["uninstall|clear|wipe*"], D, "deletes data from the phone"),
    (
        "openocd|esptool*|st-flash|avrdude|dfu-util|nrfjprog|jlinkexe|pyocd|picotool",
        &["*erase*|--recover|recover"],
        I,
        "erases the memory of a device",
    ),
    ("espefuse*", &["burn*|write_protect*|set_flash_voltage"], I, "burns the fuses of a device: there is no way back"),
    ("fastboot", &["erase|flash*|oem|flashing|-w|format*"], I, "erases the phone"),
    ("simctl|xcrun", &["erase|delete"], D, "deletes a simulator with its data"),
    // Infrastructure and what is out of this machine.
    ("terraform|tofu|terragrunt", &["destroy|-destroy|--destroy"], I, "destroy: tears down infrastructure"),
    (
        "terraform|tofu|terragrunt",
        &["apply", "-auto-approve*|--auto-approve*"],
        I,
        "changes the infrastructure without showing what",
    ),
    ("terraform|tofu|terragrunt", &["state|workspace", "rm|mv|push|delete"], I, "loses track of infrastructure"),
    (
        "pulumi|cdk|cdktf|serverless|sls|sam|copilot|eb|kops|eksctl",
        &["destroy|remove|rm|delete|terminate"],
        I,
        "tears down infrastructure",
    ),
    ("pulumi", &["up|update", "--yes|-y"], I, "changes the infrastructure without showing what"),
    ("rclone", &["sync|purge|delete|deletefile|move|rmdirs"], D, "deletes what the source does not have"),
    ("npm|pnpm|yarn|bun", &["unpublish|deprecate"], I, "takes a published package away from who uses it"),
    (
        "npm|pnpm|yarn|bun|cargo|poetry|flit|uv|vsce|ovsx|hatch|lerna|dart|flutter",
        &["publish"],
        D,
        "publishes for everybody: a version cannot be taken back",
    ),
    (
        "twine|gem|nuget|dotnet|mvn|gradle",
        &["upload|push|deploy|publish"],
        D,
        "publishes for everybody: a version cannot be taken back",
    ),
    ("cargo", &["yank"], D, "takes a published version away from who uses it"),
    ("npm|pnpm|yarn|bun", &["set|config", "*registry*|strict-ssl*"], D, "changes where packages come from"),
    ("pip|pip3|pipx|uv", &["--trusted-host*"], D, "installs code without checking who sends it"),
    ("gem", &["sources", "-a|--add*"], D, "takes packages from another source"),
    (
        "npm|pnpm|yarn|bun|pip|pip3|gem|brew|go",
        &["http://*"],
        D,
        "installs code over a connection that anybody can change",
    ),
    ("brew", &["--zap|--ignore-dependencies"], D, "deletes more than the program"),
    (
        "apt|apt-get|dnf|yum|zypper|apk|snap|flatpak",
        &["purge|autoremove|--purge|--delete-data"],
        D,
        "deletes programs with their settings",
    ),
    ("journalctl", &["--vacuum*"], D, "deletes the logs of the system"),
    ("mogrify", &[], D, "overwrites the pictures themselves"),
    ("exiftool", &["-overwrite_original*"], D, "writes over the pictures, keeping no copy"),
    ("tar|bsdtar|gtar", &["--remove-files"], D, "deletes the files it packs"),
    ("tar|bsdtar|gtar", &["--checkpoint-action=exec*|--to-command*"], D, "runs a command while it works"),
    ("gh", &["edit|create", "--public|public|--visibility=public"], D, "shows a repository to everybody"),
    ("gh", &["merge", "--admin"], D, "merges past the checks of the repository"),
    ("7z|7za|7zz", &["-sdel"], D, "deletes the files it packs"),
    ("zip", &["-m|--move"], D, "deletes the files it packs"),
    ("hg|svn|jj|dvc", &["purge|strip|abandon|destroy|gc|revert"], D, "deletes work that was not saved elsewhere"),
    ("remove-item|ri|format-volume|clear-disk", &["-*"], I, "deletes for good"),
];

/// The command lines of services out of this machine: what they delete does not come back.
const CLOUDS: &str = "aws|gcloud|gsutil|az|doctl|hcloud|linode-cli|oci|ibmcloud|openstack|s3cmd|mc|b2|wrangler|vercel|\
     netlify|firebase|heroku|fly|flyctl|railway|render|neonctl|turso|pscale|gh|glab|sentry-cli|stripe|auth0|bq|\
     supabase";
const CLOUD_VERBS: &str = "delete*|destroy*|terminate*|remove*|purge*|rb|rm|del|drop*|deregister*|revoke*|*:destroy|\
     *:delete|*:reset|*:remove|--delete|disable-*";
/// What opens something to the whole internet, in any of them.
const TO_EVERYBODY: [&str; 6] =
    ["public-read", "allusers", "allauthenticatedusers", "0.0.0.0/0", "::/0", "--allow-unauthenticated"];
/// Whoever gets one of these can do everything.
const EVERY_RIGHT: [&str; 4] = ["administratoraccess", "roles/owner", "roles/editor", "cluster-admin"];

/// Verbs that say it, for the programs nobody wrote a rule for.
const VERBS: [&str; 13] = [
    "delete",
    "destroy",
    "purge",
    "wipe",
    "erase",
    "drop",
    "nuke",
    "flush",
    "flushall",
    "truncate",
    "terminate",
    "obliterate",
    "factory-reset",
];

/// Programs whose arguments are text to read, search or say: a dangerous word there does nothing.
const READERS: &str = "echo|printf|print|say|grep|egrep|fgrep|rg|ag|ack|cat|bat|less|more|head|tail|wc|sort|uniq|cut|\
     tr|diff|cmp|comm|man|tldr|apropos|which|type|whatis|whereis|test|[|[[|expr|touch|mkdir|ls|ll|exa|eza|tree|stat|\
     file|du|df|open|code|vim|vi|nvim|nano|emacs|subl|jq|yq|sed|cd|pushd|for|case|select|function|export|read|\
     return|claude|codex|agy|magi|ollama|llm|logger|notify-send";

pub(crate) fn only_reads(prog: &str) -> bool {
    READERS.split('|').any(|r| r == prog)
}

/// Does `word` match one of the alternatives of `pattern`?
fn hit(pattern: &str, word: &str) -> bool {
    let lower = word.to_lowercase();
    pattern.split('|').any(|p| {
        let letter = p.len() == 2 && p.starts_with('-') && p != "-*";
        if letter {
            // A letter keeps its case, and may stand among others: `-fv`.
            let cluster = word.starts_with('-') && !word.starts_with("--") && word.len() <= 5;
            return word == p || (cluster && word.contains(&p[1..]));
        }
        let inside = p.strip_prefix('*').and_then(|p| p.strip_suffix('*'));
        match (inside, p.strip_suffix('*'), p.strip_prefix('*')) {
            (Some(x), _, _) => lower.contains(x),
            (_, Some(start), _) => lower.starts_with(start),
            (_, _, Some(end)) => lower.ends_with(end),
            _ => lower == p,
        }
    })
}

/// What `prog args` destroys, as far as is known.
pub(crate) fn check(prog: &str, args: &[String]) -> Vec<(RiskClass, String)> {
    let mut out = Vec::new();
    // `-h` alone asks for help; before something else it is a host: `redis-cli -h prod flushall`.
    const REHEARSALS: &str = "--dry-run|--dryrun|--help|--version|--generate-cli-skeleton*";
    let previews = hit("terraform|tofu|terragrunt|pulumi", prog) && args.iter().any(|a| hit("plan|preview", a));
    // `kubectl --dry-run=none` does it for real.
    let tries = |a: &str| a.strip_prefix("--dry-run=").is_some_and(|v| !hit("none|false|no|off|0|", v));
    let rehearsal = |a: &String| hit(REHEARSALS, a) || tries(a);
    let searches = matches!(prog, "gh" | "glab") && args.first().is_some_and(|a| a == "search");
    if previews || searches || args.iter().any(rehearsal) || args.last().is_some_and(|a| a == "-h") {
        return out;
    }
    if prog == "kill" && args.len() > 1 && args.last().is_some_and(|a| a == "-1") {
        out.push((I, "kill: stops every process".into()));
    }
    for (programs, words, class, why) in RULES {
        if hit(programs, prog) && words.iter().all(|w| args.iter().any(|a| hit(w, a))) {
            out.push((*class, format!("{prog}: {why}")));
        }
    }
    if hit(CLOUDS, prog) {
        // The name of a service comes first: `aws s3 rm`, `gcloud sql instances delete`. What
        // follows an option is its value: `gh pr create --title delete`.
        const ALONE: &str = "--quiet|--yes|--force|--no-*|--debug";
        let takes_value = |o: &str| o.starts_with("--") && !o.contains('=') && !hit(ALONE, o);
        let value = |i: usize| takes_value(&args[i - 1]) && !args[i].starts_with('-');
        let word = |i: usize| !args[i].contains(char::is_whitespace) && !value(i);
        let verb = (1..args.len()).find(|&i| hit(CLOUD_VERBS, &args[i]) && word(i));
        if let Some(verb) = verb.map(|i| &args[i]) {
            out.push((I, format!("{prog} {verb}: deletes something that is not on this machine")));
        }
        if args.iter().any(|a| TO_EVERYBODY.iter().any(|t| a.to_lowercase().contains(t))) {
            out.push((D, format!("{prog}: opens it to everybody on the internet")));
        }
    }
    if (hit(CLOUDS, prog) || matches!(prog, "kubectl" | "oc"))
        && args.iter().any(|a| EVERY_RIGHT.iter().any(|r| a.to_lowercase().contains(r)))
    {
        out.push((D, format!("{prog}: gives every right to somebody")));
    }
    if matches!(prog, "gh" | "glab" | "curl" | "xh" | "http" | "https") && asks_to_delete(args) {
        out.push((D, format!("{prog}: asks a server to delete something")));
    }
    if hit("pip|pip3|pipx|uv|uvx|npm|npx|pnpm|pnpx|yarn|bun|bunx|gem|cargo|brew", prog)
        && let Some(host) = args.iter().find_map(|a| elsewhere(a))
    {
        out.push((D, format!("{prog}: installs code from an address of its own ({host})")));
    }
    if out.is_empty() {
        out.extend(by_verb(prog, args));
    }
    out
}

/// The machine a package comes from, if it is not one of the usual places for code. Never the
/// whole address: a password may stand in it.
fn elsewhere(arg: &str) -> Option<&str> {
    const USUAL: [&str; 8] = [
        "github.com",
        "gitlab.com",
        "bitbucket.org",
        "pypi.org",
        "pythonhosted.org",
        "npmjs.org",
        "crates.io",
        "download.pytorch.org",
    ];
    let (scheme, rest) = arg.split_once("://")?;
    let scheme = scheme.rsplit('=').next().unwrap_or(scheme);
    let place = rest.split('/').next().unwrap_or(rest);
    let host = place.rsplit('@').next().unwrap_or(place);
    let host = host.split(':').next().unwrap_or(host);
    let usual = USUAL.iter().any(|u| host == *u || host.ends_with(&format!(".{u}")));
    (matches!(scheme, "http" | "https" | "git+http" | "git+https") && !usual).then_some(host)
}

/// `curl -X DELETE https://…`. On this machine only when it is about everything at once.
fn asks_to_delete(args: &[String]) -> bool {
    let method = args.windows(2).any(|p| matches!(p[0].as_str(), "-X" | "--request" | "--method") && p[1] == "DELETE");
    let method = method || args.iter().any(|a| matches!(a.as_str(), "-XDELETE" | "DELETE" | "--request=DELETE"));
    let here = args.iter().any(|a| a.contains("localhost") || a.contains("127.0.0.1"));
    let all = args.iter().any(|a| a.contains("_all") || a.contains('*'));
    method && (!here || all)
}

/// `foo cluster destroy`, `foo --purge`, `npm run db:drop`: the word is a command or an option of
/// its own, not a name that contains it.
fn by_verb(prog: &str, args: &[String]) -> Option<(RiskClass, String)> {
    // git and rsync have rules of their own, and the others send texts.
    if only_reads(prog) || matches!(prog, "git" | "rsync" | "find" | "curl" | "wget" | "xh" | "http" | "https") {
        return None;
    }
    let says = |w: &str| {
        let w = w.to_lowercase();
        VERBS.iter().any(|v| w == *v || w.ends_with(&format!(":{v}")) || w.starts_with(&format!("{v}:")))
    };
    let given = |i: usize| i > 0 && args[i - 1].starts_with('-');
    let commands = (0..args.len()).filter(|&i| !args[i].starts_with('-') && !given(i)).take(3);
    let commands = commands.map(|i| &args[i]).find(|a| says(a));
    let options = args.iter().find(|a| a.strip_prefix("--").is_some_and(|o| says(o) || o == "force-delete"));
    let word = commands.or(options)?;
    Some((D, format!("{prog} {word}: says it deletes")))
}

const SQL_CLIENTS: &str = "psql|mysql|mariadb|sqlite3|duckdb|clickhouse*|cockroach|bq|sqlcmd|usql|pgcli|mycli|litecli|\
     snowsql|trino|cqlsh|hive|beeline|wrangler|turso|mongosh|mongo";

pub(crate) fn speaks_sql(prog: &str) -> bool {
    hit(SQL_CLIENTS, prog)
}

/// Is the database on another machine, as far as the line says?
pub(crate) fn elsewhere_db(args: &[String]) -> bool {
    let host = |a: &str| {
        let named = a.split_once("://").map(|(_, rest)| {
            let host = rest.split('/').next().unwrap_or(rest);
            host.rsplit('@').next().unwrap_or(host).to_string()
        });
        named.or_else(|| a.strip_prefix("--host=").map(String::from))
    };
    let given = args.windows(2).filter(|p| p[0] == "-h" || p[0] == "--host").map(|p| p[1].clone());
    given.chain(args.iter().filter_map(|a| host(a))).any(|h| {
        let h = h.to_lowercase();
        let here = ["localhost", "127.0.0.1", "[::1]", "::1", "0.0.0.0", "/", "$"].iter().any(|l| h.starts_with(l));
        !h.is_empty() && !here
    })
}

/// Does it change something, even with a condition?
pub(crate) fn changes(text: &str) -> bool {
    let text = text.to_lowercase();
    ["delete from ", "update ", "insert into ", "alter table ", "drop index ", "delete", "update"].iter().any(|v| {
        text.split(';').any(|q| q.trim_start().starts_with(v.trim_end()) || (v.ends_with(' ') && q.contains(v)))
    })
}

/// What a query (or a line for mongo) deletes.
pub(crate) fn query(text: &str) -> Option<&'static str> {
    if text.contains(":memory:") {
        return None;
    }
    let text = text.to_lowercase().replace(['\n', '\t', '\\'], " ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    const DROPS: [&str; 12] = [
        "drop table",
        "drop database",
        "drop schema",
        "drop user",
        "drop role",
        "drop view",
        "drop column",
        "drop keyspace",
        "drop owned",
        "truncate ",
        "dropdatabase(",
        ".drop(",
    ];
    if DROPS.iter().any(|d| text.contains(d)) {
        return Some("deletes tables or a whole database");
    }
    if text.contains("deletemany({})") || text.contains("deletemany( {} )") || text.contains(".remove({})") {
        return Some("deletes every record");
    }
    let every = |q: &str| {
        q.split_once("delete from ").is_some_and(|(_, rest)| !rest.contains("where") && !rest.trim().is_empty())
    };
    if text.split(';').any(every) {
        return Some("deletes every record of a table");
    }
    let update = text
        .split(';')
        .any(|q| q.split_once("update ").is_some_and(|(_, rest)| rest.contains(" set ") && !rest.contains("where")));
    update.then_some("changes every record of a table")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(line: &str) -> Option<RiskClass> {
        let words: Vec<String> = line.split_whitespace().map(String::from).collect();
        check(&words[0], &words[1..]).into_iter().map(|(c, _)| c).max()
    }

    #[test]
    fn the_table_is_well_written() {
        for (programs, words, _, why) in RULES {
            assert!(!programs.is_empty() && !why.is_empty() && !why.ends_with('.'), "{programs}");
            assert!(words.iter().all(|w| !w.split('|').any(str::is_empty)), "{programs}: an empty word");
            for w in words.iter().flat_map(|w| w.split('|')) {
                // Longer words are compared in lower case, and a `*` inside means nothing.
                assert!(w.len() == 2 || w.to_lowercase() == w, "{programs}: {w}");
                assert!(w.len() < 3 || !w[1..w.len() - 1].contains('*'), "{programs}: {w}");
            }
        }
    }

    #[test]
    fn known_tools_are_known() {
        let mut wrong = Vec::new();
        for (line, wanted) in [
            ("diskutil eraseDisk APFS X disk2", Some(I)),
            ("diskutil list", None),
            ("docker compose down -v", Some(D)),
            ("docker compose down", None),
            ("kubectl delete ns prod", Some(I)),
            ("kubectl delete pod x", Some(D)),
            ("kubectl get pods", None),
            ("aws s3 rm s3://b --recursive", Some(I)),
            ("aws s3 ls", None),
            ("aws ec2 describe-instances", None),
            ("gh repo delete me/x --yes", Some(I)),
            ("gh pr create --title delete", None),
            ("redis-cli FLUSHALL", Some(I)),
            ("redis-cli get x", None),
            ("npm publish", Some(D)),
            ("npm publish --dry-run", None),
            ("npm run db:drop", Some(D)),
            ("npm run build", None),
            ("iptables -F", Some(I)),
            ("iptables -L", None),
            ("unknown-tool cluster destroy x", Some(D)),
            ("redis-cli -h db.example.com FLUSHALL", Some(I)),
            ("kill -9 -1", Some(I)),
            ("terraform plan -destroy", None),
            ("aws rds delete-db-instance --generate-cli-skeleton input", None),
            ("kill -15 1234", None),
            ("kill -1 1234", None),
            ("gh search issues delete", None),
            ("gcloud projects --quiet delete x", Some(I)),
            ("pip install --index-url https://download.pytorch.org/whl/cpu torch", None),
            ("pip install --index-url=https://example.net/simple x", Some(D)),
            ("grep delete x", None),
            ("curl -X DELETE https://api.example.com/v1/users/3", Some(D)),
            ("curl -X DELETE http://localhost:3000/items/3", None),
            ("curl -X DELETE localhost:9200/_all", Some(D)),
        ] {
            wrong.extend((class(line) != wanted).then_some(line));
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn queries_that_delete() {
        for q in ["DROP TABLE users", "drop  database x;", "TRUNCATE logs", "DELETE FROM users;", "UPDATE x SET a=1"] {
            assert!(query(q).is_some(), "{q}");
        }
        for q in ["SELECT * FROM users", "DELETE FROM users WHERE id = 3", "update x set a=1 where b=2", "db.stats()"] {
            assert_eq!(query(q), None, "{q}");
        }
        assert!(query("db.dropDatabase()").is_some() && query("db.users.deleteMany({})").is_some());
    }
}
