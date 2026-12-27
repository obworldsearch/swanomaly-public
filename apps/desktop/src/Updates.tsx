// Version and updates: the installed version and a signed update check. Only the installed app can check; the preview says so.
import { useState } from "react";

import { t } from "@swanomaly/i18n";
import { Badge, Button } from "@swanomaly/ui/components";

import { commands, insideApp, message } from "./commands.ts";
import { Card, ErrorNote, Facts, Note, Page } from "./ui.tsx";
import { UPDATER_BUILT, VERSION } from "./version.ts";

export function UpdatesScreen() {
  const inApp = insideApp();
  const [status, setStatus] = useState<string | null>(null);
  const [available, setAvailable] = useState<{ version: string; date: string | null; notes: string | null } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const run = <T,>(p: Promise<T>, done: (v: T) => void) => {
    setBusy(true);
    setError(null);
    p.then(done)
      .catch((e: unknown) => setError(message(e)))
      .finally(() => setBusy(false));
  };
  return (
    <Page title="Version and updates" subtitle={t(UPDATER_BUILT ? "desktop.updates.intro" : "desktop.updates.manualIntro")}>
      <Card title="This app">
        <Facts
          rows={[
            { label: "Version", value: <span className="tabular" data-testid="version">{VERSION}</span> },
            ...(UPDATER_BUILT ? [{ label: "Status", value: available ? <Badge tone="info" icon="download">{`Version ${available.version} available`}</Badge> : <Badge tone="success" icon="check-circle">{status ? "Up to date" : "Not checked yet"}</Badge> }] : []),
          ]}
        />
      </Card>
      <Card title={UPDATER_BUILT ? "Check for updates" : "New versions"}>
        {!UPDATER_BUILT ? (
          <Note icon="info">{t("desktop.updates.manual")}</Note>
        ) : inApp ? (
          <div className="dk-stack">
            <div className="dk-row">
              <Button
                variant="secondary"
                loading={busy && !available}
                onClick={() =>
                  run(commands.updateCheck(), (u) => {
                    setAvailable(u.available);
                    setStatus(u.available ? t("desktop.updates.available", { version: u.available.version }) : t("desktop.updates.none", { version: u.current }));
                  })
                }
              >
                {busy && !available ? t("desktop.updates.checking") : t("desktop.updates.check")}
              </Button>
              {available ? (
                <Button variant="primary" iconStart="download" loading={busy} onClick={() => run(commands.updateInstall(), () => setStatus(t("desktop.updates.installing")))}>
                  {t("desktop.updates.install")}
                </Button>
              ) : null}
            </div>
            {status ? (
              <p role="status" data-testid="update-status">
                {status}
              </p>
            ) : null}
            {available?.notes ? <p className="dk-muted dk-measure">{available.notes}</p> : null}
          </div>
        ) : (
          <Note icon="info">{t("desktop.updates.devOnly")}</Note>
        )}
        {error ? <ErrorNote error={error} /> : null}
      </Card>
    </Page>
  );
}
