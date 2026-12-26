/**
 * "Report a problem": puts together what's needed to help somebody, shows it, and
 * copies it on the way to GitHub. Nothing is sent by itself, and the text can be
 * changed first.
 */
import { useState, type ReactElement } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { Modal } from '../../components/Modal';
import { api } from '../../lib/api';
import { FOCUS_CARDS } from '../../lib/focus';
import { useStore } from '../../state';
import { FileTextIcon } from './icons';

const NEW_ISSUE = 'https://github.com/KelboLive/VIceBench/issues/new?template=problem.yml';

export function ProblemReportCard(): ReactElement {
  const { applyState, pushToast } = useStore();
  const [report, setReport] = useState<string | null>(null);
  const [writing, setWriting] = useState(false);

  const failed = (err: unknown) => {
    console.error('problem report failed', err);
    pushToast(err instanceof Error ? err.message : String(err), 'Error');
  };
  const write = () => {
    setWriting(true);
    api.problemReport().then(setReport).catch(failed).finally(() => setWriting(false));
  };
  const send = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      await openUrl(NEW_ISSUE);
      pushToast('Copied. Paste it into the page that opened in your browser.', 'Info');
      setReport(null);
    } catch (err) {
      failed(err);
    }
  };
  const save = (text: string) =>
    api.exportTextFileDialog(text, 'VIceBench problem report.txt').then(applyState).catch(failed);

  return (
    <div className="card" data-focus-card={FOCUS_CARDS.errorlog}>
      <div className="row">
        <h3 className="m-0 with-icon">
          <FileTextIcon />
          Report a problem
        </h3>
        <span className="spacer" />
        <button type="button" className="btn small ghost" disabled={writing} onClick={write}>
          {writing ? 'Putting it together…' : 'Make a report'}
        </button>
      </div>
      <p className="desc" style={{ marginTop: 6 }}>
        What went wrong, your versions, and the check above, in one text for whoever helps you. Your
        name is taken out, and you see it before it goes anywhere.
      </p>
      {report !== null && (
        <Modal title="Problem report" onClose={() => setReport(null)}>
          <div className="card problem-text">
            <h3 className="m-0">This is all of it</h3>
            <p className="desc">
              Your Windows name and your PC’s name are taken out. What’s on GitHub can be read by
              anyone, so take out anything else you’d rather keep to yourself.
            </p>
            <textarea
              aria-label="Problem report"
              spellCheck={false}
              value={report}
              onChange={e => setReport(e.target.value)}
            />
            <div className="row">
              <button type="button" className="btn ghost" onClick={() => setReport(null)}>
                Close
              </button>
              <button type="button" className="btn ghost" onClick={() => void save(report)}>
                Save as a file…
              </button>
              <button type="button" className="btn teal" onClick={() => void send(report)}>
                Copy it and open GitHub
              </button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
