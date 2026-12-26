/** A scene somebody sent, before it's one of yours. */
import { useMemo, type ReactElement } from 'react';
import type { SharedScene } from '../lib/api';
import { Modal } from '../components/Modal';
import { PluginLink } from '../components/PluginLink';
import { pluginNamed } from '../lib/plugins';
import { useLive, useStore } from '../state';
import { aboutLong } from '../tabs/scenes/helpers';
import { RoutePicture } from './RoutePicture';
import { WHAT, howFar, lineOf, styleOf, weatherOf } from './words';

export function SceneArrived({
  scene,
  left,
  busy,
  onAdd,
  onAddAll,
  onTry,
  onStop,
  onShow,
  onInstall,
  onClose,
}: {
  scene: SharedScene;
  /** How many there are to look at, this one included. */
  left: number;
  busy: boolean;
  onAdd: () => void;
  onAddAll: () => void;
  onTry: () => void;
  onStop: () => void;
  /** Go to the scenes: it's there already. */
  onShow: () => void;
  /** On the way to install what it needs. */
  onInstall: () => void;
  onClose: () => void;
}): ReactElement {
  const { state } = useStore();
  const { live } = useLive();
  const line = useMemo(() => lineOf(scene), [scene]);
  const far = howFar(line);
  const long = scene.duration_s > 0 ? aboutLong(scene.duration_s) : null;
  const attached = live?.attached ?? false;
  const playing = live?.playing ?? false;

  // What has to be installed first, each once, as a way to install it.
  const plugins = new Map<string, string>();
  if ((state?.config.vicehook_plugin_dir ?? null) === null) plugins.set('plugin-natives', 'the VIceBench plugin');
  const others: string[] = [];
  for (const mod of scene.requires_mods) {
    const plugin = pluginNamed(mod);
    if (plugin === null) others.push(mod);
    else if (plugin === 'plugin-kerosene' && (state?.config.kerosene_addon_dir ?? null) !== null) continue;
    // The VIceBench plugin itself is known to be there or not.
    else if (plugin !== 'plugin-natives') plugins.set(plugin, mod);
  }
  if (scene.vehicle_needs_kerosene) plugins.set('plugin-kerosene', 'Kerosene');
  const layer =
    scene.layer !== null && scene.layer !== state?.runner.auto
      ? (state?.runner.options.find(o => o.id === scene.layer)?.display_name ?? scene.layer)
      : null;

  const rows: [string, string | null][] = [
    ['Vehicle', scene.kind === 'Flight' ? null : scene.vehicle],
    ['Driving', styleOf(scene)],
    ['Weather', weatherOf(scene)],
    ['Made on', layer],
    ['Also uses', others.length > 0 ? others.join(', ') : null],
  ];
  const note = scene.already
    ? 'You already have this scene.'
    : scene.added_as !== scene.name
      ? `You have one with this name, so it’s added as “${scene.added_as}”.`
      : null;

  return (
    <Modal title="Someone sent you a scene" onClose={onClose}>
      <div className={line.length > 0 ? 'share-card arrived' : 'share-card arrived no-map'}>
        <p className="share-lead">{left > 1 ? `Someone sent you ${left} scenes. The first:` : 'Someone sent you a scene'}</p>
        <h2>{scene.name}</h2>
        <div className="share-body">
          {line.length > 0 && <RoutePicture line={line} shape={1.36} label={`The way ${scene.name} goes, on the map`} />}
          <div className="share-facts">
            <div className="share-far">
              <b>{far ?? long ?? 'One place'}</b>
              <span>
                {WHAT[scene.kind]}
                {far !== null && long !== null && `, ${long}`}
              </span>
            </div>
            <dl>
              {rows.map(
                ([what, value]) =>
                  value !== null && (
                    <div key={what}>
                      <dt>{what}</dt>
                      <dd>{value}</dd>
                    </div>
                  ),
              )}
              {plugins.size > 0 && (
                <div>
                  <dt>Needs</dt>
                  <dd onClick={onInstall}>
                    {[...plugins].map(([plugin, name]) => (
                      <PluginLink key={plugin} plugin={plugin as Parameters<typeof PluginLink>[0]['plugin']}>
                        Install {name}
                      </PluginLink>
                    ))}
                  </dd>
                </div>
              )}
            </dl>
            {scene.needs_heights && (
              <p>It hasn’t been flown yet. The first time takes a few minutes longer, while the game measures the ground.</p>
            )}
            {scene.has_settings && (
              <p>
                Runs use the sender’s game settings, so your results compare with theirs. Yours come back afterwards.
              </p>
            )}
          </div>
        </div>
        <div className="share-actions">
          {note !== null ? (
            <span className="share-note">{note}</span>
          ) : (
            scene.can_try && !attached && <span className="share-note">Start the game to try it first.</span>
          )}
          {(!scene.already || left === 1) && (
            <button type="button" className="btn ghost" onClick={onClose}>
              {scene.already ? 'Close' : left > 1 ? 'Skip' : 'Not now'}
            </button>
          )}
          {scene.can_try &&
            (playing ? (
              <button type="button" className="btn" disabled={busy} onClick={onStop}>
                Stop
              </button>
            ) : (
              <button
                type="button"
                className="btn"
                disabled={busy || !attached}
                title={attached ? 'Runs it once in the game, without adding it' : 'Start the game first'}
                onClick={onTry}
              >
                Try it now
              </button>
            ))}
          {left > 1 && (
            <button type="button" className="btn" disabled={busy} onClick={onAddAll}>
              Add all {left}
            </button>
          )}
          {scene.already ? (
            <button type="button" className="btn primary" onClick={onShow}>
              {left > 1 ? 'Next' : 'Go to your scenes'}
            </button>
          ) : (
            <button type="button" className="btn primary" disabled={busy} onClick={onAdd}>
              Add scene
            </button>
          )}
        </div>
      </div>
    </Modal>
  );
}
