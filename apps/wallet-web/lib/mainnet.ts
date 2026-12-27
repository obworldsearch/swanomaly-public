// The state of the launch banner, read by this server (see @swanomaly/ui/phase). SWANOMALY_PHASE=live switches it off by hand.
import { mainnetWatch } from "@swanomaly/ui/phase";

export const mainnetState = mainnetWatch(process.env.SWANOMALY_API ?? process.env.SWANOMALY_PUBLIC_API ?? "http://localhost:38550", {
  override: process.env.SWANOMALY_PHASE,
});
