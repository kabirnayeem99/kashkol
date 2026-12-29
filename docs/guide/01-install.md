# 1. Install, start and uninstall

[Contents](readme.md) · Next: [2. Library](02-library.md)

The steps to install are in [Install Kashkol on a Kindle](../install.md). You need a jailbroken Kindle, KUAL and KOReader. There is one file for each group of Kindle models: take the one with your model in its name. This page tells you what you see after the installation.

## Start Kashkol

You can start Kashkol in two ways: with the framework or without it. The framework is the Kindle's own interface. Each way has an entry in the Kindle library and one in KUAL.

| Where | Entry | What it does |
|---|---|---|
| The Kindle library | **Kashkol** | Starts it, and the Kindle's interface waits. |
| The Kindle library | **Kashkol (no framework)** | Starts it with more memory, but the Kindle's interface stops until you exit. |
| KUAL | **Start Kashkol** | Same as **Kashkol**. |
| KUAL | **Start Kashkol (no framework)** | Same as **Kashkol (no framework)**. |

## A Kindle that has not been tested

On an untested Kindle, Kashkol first shows this text: "Kashkol has not been tested on this Kindle. Tap Continue to try it, or Exit to go back." Tap **Continue** to start. Tap **Exit** to leave.

Kashkol does not warn about a Paperwhite 4 with other firmware. Page 11 lists the models.

## Leave Kashkol

1. In the library, tap the three dots at the top right.
2. Tap **Exit Kashkol**.
3. A box with the words **Close Kashkol?** opens. Tap **Exit to Kindle** to leave. Tap **Cancel** to stay. A tap outside the box also closes it, and you stay in Kashkol.

<p>
<a href="../screens/guide/library-menu.png"><img src="../screens/guide/library-menu.png" width="230" alt="The menu of the library with Exit Kashkol"></a>
<a href="../../kindle/crates/ui/tests/golden/exit.png"><img src="../../kindle/crates/ui/tests/golden/exit.png" width="230" alt="The question before Kashkol closes"></a>
</p>

## Update and remove

To update, follow [Install Kashkol on a Kindle](../install.md). Do not copy folders by hand. The folder `kashkol` on the Kindle holds your reading data.

To remove Kashkol, follow the removal steps in [Install Kashkol on a Kindle](../install.md). Your reading data and settings stay, unless you choose to delete them.

Next: [2. Library](02-library.md)
