Bumps [ssh2-sftp-client](https://github.com/theophilusx/ssh2-sftp-client) from 12.1.1 to 13.0.1.
<details>
<summary>Release notes</summary>
<p><em>Sourced from <a href="https://github.com/theophilusx/ssh2-sftp-client/releases">ssh2-sftp-client's releases</a>.</em></p>
<blockquote>
<h2>Security bug fix</h2>
<p>A security issue in the downloadDir() method was identified by kochoi95. The vulnerability could allow a malicious remote sftp server write arbitrary data to a location outside the destination directory set in a call to downloadDir() by returning filenames with special characters i.e. '../' and './'. The problem was that the filenames returned by the call to the remote server's ls method were joined onto the destination directory path without sanitisation and escaping of characters with special meanings in directory paths, such as '..', '.' and '/'.</p>
<p>For an attacker to use this exploit, they must first get the client to connect to a malicious sftp server which will return the dangerous filename spec and the destination directory path for the malicious payload must exist and the client must be running with sufficient permissions to enable writing of files to the destination directory.</p>
<p>This issue has been addressed and a fix applied to version 13.0.0 and 13.0.1 Only versions prior to v13.0.0 are vulnerable.</p>
<h2>Move to ESM</h2>
<p>This is a breaking release.</p>
<ul>
<li>The package is now an ES module (ESM only). Use import SftpClient from 'ssh2-sftp-client' in new code.
- The minimum supported Node version is now 22.12.0. Node 18 and 20 are no longer supported.</li>
<li>Code which still uses CommonJS can keep using const SftpClient = require('ssh2-sftp-client') on Node 22.12.0 and later, which can load ES modules with require(). The package exports the class as module.exports, so existing require() code gets the class itself and not a namespace object. On Node 22.12.x, require() of an ES module prints an ExperimentalWarning to stderr the first time it is used. The warning is harmless. Use import instead (or a newer Node release) to avoid it.</li>
<li>The package now has an exports map. Only the package name can be imported (ssh2-sftp-client). Deep imports such as ssh2-sftp-client/src/utils.js and require('ssh2-sftp-client/package.json') are no longer possible.</li>
<li>TypeScript declarations are now included with the package.</li>
<li>Development tooling changes (not visible to users of the package): the tests, examples and lint config are ESM, coverage uses c8 and mocha is upgraded to v12.</li>
</ul>
</blockquote>
</details>
<details>
<summary>Commits</summary>
<ul>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/fc33b4b07fc312157ca166176c9584970a106537"><code>fc33b4b</code></a> Update README. Bump version and remove v12 change details</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/5b3df8d58d340cf765cfe901ff7dccf9584387ee"><code>5b3df8d</code></a> Pre-release housekeeping</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/753770373c498500567d0332f562167e854c85b0"><code>7537703</code></a> chore: bump version to 13.0.1</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/0a2ededc76798cf600abed6e1f7ca4d8af29645d"><code>0a2eded</code></a> docs: add changelog entry for downloadDir path traversal fix</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/caf6ad84e3b001c47f8473b30c6e348bbf431f28"><code>caf6ad8</code></a> fix: reject path traversal in downloadDir entry names (CWE-22)</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/ce1e0938ae165ff9f570e1c8c9d4dfe54a9e071d"><code>ce1e093</code></a> Update README</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/e1b87aa8b81cd2688f2b54c3f203c00c7998ed00"><code>e1b87aa</code></a> test: add error-path and unit tests, fix rcopy assertions</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/4931f2b0a0f91f9731b6c285a3cf3d828a9015c3"><code>4931f2b</code></a> chore: require ssh2 ^1.17.0</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/3db8bf731a4ad7d0804659ef576abfaf720251a7"><code>3db8bf7</code></a> chore: resolve deferred review items</li>
<li><a href="https://github.com/theophilusx/ssh2-sftp-client/commit/48cd6f302dee3eeccb393d3f6edcd53aecea028f"><code>48cd6f3</code></a> chore: add files allowlist, main/types fields; guard removeRemoteIfExists to ...</li>
<li>Additional commits viewable in <a href="https://github.com/theophilusx/ssh2-sftp-client/compare/v12.1.1...v13.0.1">compare view</a></li>
</ul>
</details>
<br />

