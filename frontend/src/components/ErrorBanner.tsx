/** Something that went wrong, across the top of a tab. When a plugin is what's
 * missing, the way to install it is right there. */
import type { ReactElement } from 'react';
import { pluginToInstall } from '../lib/plugins';
import { PluginLink } from './PluginLink';

export function ErrorBanner({ message }: { message: string | null }): ReactElement | null {
  if (message === null) return null;
  const plugin = pluginToInstall(message);
  return (
    <div className="banner error">
      <span>
        {message}
        {plugin !== null && (
          <>
            {' '}
            <PluginLink plugin={plugin}>Open the plugins</PluginLink>
          </>
        )}
      </span>
    </div>
  );
}
