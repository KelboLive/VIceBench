/** What came out of a test, in a sentence. */
import type { AbTest, RunRecord, SettingRow } from './api';
import { dispVal } from './format';
import { computeVerdict, eligibleRuns, median, noiseBand, stdDev } from './verdict';

/** With fewer runs than this of each, a difference can be luck
 * (`MIN_RUNS_PER_ARM`). */
const ENOUGH = 3;

export interface TestWords {
  /** The result, or how far it is. */
  title: string;
  /** Whether the title is a result. */
  done: boolean;
  /** Runs that still have to be made. */
  left: number;
  /** The scene, how many runs, and when. */
  about: string;
}

/** Whether VIceBench makes all of its runs by itself (`AbTest::by_itself`). */
export const byItself = (test: AbTest): boolean => test.arms.every(a => a.value !== null);

/** What an arm is called. A setting's value is shown the way its picker does. */
export function armName(test: AbTest, label: string): string {
  return test.axis === 'Settings' && byItself(test) ? dispVal(label) : label;
}

const weatherName = (id: string): string => id.replace(/^am_/, '').replace(/_/g, ' ');

/** What's being tested: "Upscaler mode", "Upscaler mode in rain", "Weather". */
export function testSubject(test: AbTest, settings: SettingRow[]): string {
  const setting = settings.find(s => s.key === test.target_setting)?.label ?? test.target_setting;
  const what =
    test.axis === 'Settings'
      ? (setting ?? 'A setting')
      : test.axis === 'Weather'
        ? 'Weather'
        : test.arms.map(a => a.label).join(' or ');
  return test.weather === null ? what : `${what} in ${weatherName(test.weather)} weather`;
}

/** "today", "yesterday", "3 days ago", or the date from a month on. */
export function daysAgo(iso: string, now: Date = new Date()): string {
  const then = new Date(iso);
  if (Number.isNaN(then.getTime())) return '';
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / 86_400_000;
  const days = day(now) - day(then);
  if (days <= 0) return 'today';
  if (days === 1) return 'yesterday';
  return days < 31 ? `${days} days ago` : then.toLocaleDateString();
}

export function testWords(test: AbTest, history: RunRecord[], settings: SettingRow[]): TestWords {
  const subject = testSubject(test, settings);
  const { arms } = computeVerdict(test, history);
  const wanted = test.repetitions * test.arms.length;
  const left = arms.reduce((sum, a) => sum + Math.max(0, test.repetitions - a.run_count), 0);
  const made = arms.reduce((sum, a) => sum + a.run_count, 0);
  const runs = `${made} ${made === 1 ? 'run' : 'runs'}`;
  const about = [test.scene_name, runs, daysAgo(test.created_at)].filter(part => part !== '').join(', ');
  if (left > 0) {
    const title = made === 0 ? `${subject}: no runs yet` : `${subject}: ${wanted - left} of ${wanted} runs done`;
    return { title, done: false, left, about };
  }
  const byFps = arms
    .map(a => {
      const fps = eligibleRuns(test, history)
        .filter(r => r.arm_id === a.arm_id)
        .map(r => r.stats.avg_fps);
      return { name: armName(test, a.label), fps: median(fps), spread: stdDev(fps), runs: fps.length };
    })
    .sort((a, b) => b.fps - a.fps);
  const [best, worst] = [byFps[0], byFps[byFps.length - 1]];
  if (best === undefined || best === worst || worst.fps <= 0) {
    return { title: `${subject}: ${best === undefined ? 'nothing to compare' : `${Math.round(best.fps)} fps`}`, done: true, left, about };
  }
  const pct = Math.round((best.fps / worst.fps - 1) * 100);
  const enough = Math.min(best.runs, worst.runs) >= ENOUGH;
  const luck = enough && best.fps - worst.fps <= noiseBand(best.spread, worst.spread);
  if (pct < 1 || luck) return { title: `${subject}: no real difference`, done: true, left, about };
  return {
    title: `${subject}: ${best.name} gives you ${pct}% more FPS than ${worst.name}`,
    done: true,
    left,
    about: enough ? about : `${about}. With so few runs it can be luck`,
  };
}

const count = (n: number, one: string, more: string) => `${n} ${n === 1 ? one : more}`;

/** "12 minutes", "1 hour 10 minutes". */
export function howLong(minutes: number): string {
  const whole = Math.max(1, Math.round(minutes));
  const hours = Math.floor(whole / 60);
  const rest = whole % 60;
  const min = count(rest, 'minute', 'minutes');
  if (hours === 0) return min;
  return rest === 0 ? count(hours, 'hour', 'hours') : `${count(hours, 'hour', 'hours')} ${min}`;
}

/** The side of a comparison made by hand that needs runs next. */
export function nextArm(test: AbTest, history: RunRecord[]): string {
  return computeVerdict(test, history).arms.find(a => a.below_repetitions)?.arm_id ?? test.control_arm_id;
}
