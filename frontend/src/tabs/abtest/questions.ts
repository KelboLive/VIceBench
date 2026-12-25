/** What a test can find out. The person picks a question, not a method. */
import type { AbAxis } from '../../lib/api';

export type Question = 'setting' | 'version' | 'weather' | 'steady' | 'reference' | 'own';

export const QUESTIONS: { id: Question; title: string; about: string }[] = [
  { id: 'setting', title: 'What does a setting cost?', about: 'Try two or more values of it, also in other weather.' },
  { id: 'version', title: 'Did an update change anything?', about: 'Of the game, a layer or your driver.' },
  { id: 'weather', title: 'How much does the weather matter?', about: 'The same scene in rain and in sun.' },
  { id: 'steady', title: 'How steady are my results?', about: 'The same thing a few times over.' },
  { id: 'reference', title: 'How does my PC do?', about: 'All the reference scenes, one after another.' },
  { id: 'own', title: 'Something I change myself', about: 'A mod, a config file, anything else.' },
];

/** The ones where the person makes the change between runs. */
export const BY_HAND: Partial<Record<Question, AbAxis>> = { version: 'Build', own: 'Custom' };
