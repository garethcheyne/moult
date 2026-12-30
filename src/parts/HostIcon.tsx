import { siBitbucket, siCodeberg, siForgejo, siGit, siGitea, siGithub, siGitlab } from 'simple-icons'

// simple-icons no longer carries Microsoft's marks.
const DEVOPS = 'M0 8.877L2.247 5.91l8.405-3.416V.022l7.37 5.393L2.966 8.338v8.225L0 15.707zm24-4.45v14.651l-5.753 4.9-9.303-3.057v3.056l-5.978-7.416 15.057 1.798V5.415z'
const MARKS: Record<string, string> = {
  GitHub: siGithub.path, GitLab: siGitlab.path, Bitbucket: siBitbucket.path, Codeberg: siCodeberg.path, 'Azure DevOps': DEVOPS,
}

/** The mark of the site a repository is on, or Git's own. */
export function HostIcon({ host }: { host: string | null }) {
  const own = host?.includes('gitea') ? siGitea.path : host?.includes('forgejo') ? siForgejo.path : siGit.path
  return <svg className="host" viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d={(host && MARKS[host]) || own} /></svg>
}
