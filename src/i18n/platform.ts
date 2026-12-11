import type { MessageKey } from './en';

/** Système qui fait tourner l'app, lu dans l'identité de la WebView (WebView2, WebKitGTK, WKWebView). */
export type Platform = 'windows' | 'linux' | 'macos';

export function detectPlatform(userAgent: string = navigator.userAgent): Platform {
  if (/Windows/i.test(userAgent)) return 'windows';
  if (/Mac OS X|Macintosh/i.test(userAgent)) return 'macos';
  if (/Linux|X11/i.test(userAgent)) return 'linux';
  return 'windows';
}

export const PLATFORM: Platform = detectPlatform();

type Overrides = Partial<Record<MessageKey, string>>;

/**
 * Textes qui nomment Windows (périphériques par défaut, coffre des clés, démarrage) : leur version
 * Linux et macOS. Les dictionnaires `fr` et `en` gardent la version Windows. Le français suit les
 * règles de `fr.ts` (espace insécable avant « : », fine insécable avant ; ! ? %).
 */
const OVERRIDES: Record<Exclude<Platform, 'windows'>, Record<'fr' | 'en', Overrides>> = {
  linux: {
    fr: {
      'login.checking': 'Vérification de votre session…',
      'tour.setupAzureBody': 'Collez votre clé et votre région Azure Speech. Elles sont rangées dans le trousseau de clés du système, pas dans l’app.',
      'tour.setupMistralBody': 'Collez votre clé Mistral. Elle est rangée dans le trousseau de clés du système, pas dans l’app.',
      'tour.devicesBody': 'Votre voix est captée par le micro, celle des autres participants sur la sortie audio (casque ou haut-parleurs). Par défaut, ce sont ceux du système.',
      'record.deviceDefault': 'Par défaut du système ({name})',
      'record.deviceDefaultUnknown': 'Par défaut du système',
      'record.deviceMissing': '« {name} » n’est pas branché : le périphérique par défaut du système sera utilisé.',
      'settings.startupDisabledByUser': 'Le lancement au démarrage a été coupé dans les réglages du système : réactivez SealedScribe dans les applications au démarrage.',
      'settings.launchAtStartup': 'Lancer SealedScribe à l’ouverture de session',
      'settings.keysHelp': 'Stockées dans le trousseau de clés du système (Secret Service). L’application ne les réaffiche jamais.',
      'settings.removeAiKeysDescription': 'Le point de terminaison, la clé et le modèle des résumés IA seront supprimés du trousseau de clés du système. Les résumés ne fonctionneront plus tant que vous ne les aurez pas saisis à nouveau.',
      'settings.removeSpeechKeysDescription': 'La clé et la région Azure Speech seront supprimées du trousseau de clés du système. La transcription Azure ne fonctionnera plus tant que vous ne les aurez pas saisies à nouveau. La transcription locale n’est pas concernée.',
      'settings.mistralKeyHelp': 'Une seule clé pour la transcription et le résumé, à créer sur console.mistral.ai. Stockée dans le trousseau de clés du système : l’application ne la réaffiche jamais.',
      'settings.removeMistralKeyDescription': 'La clé Mistral AI sera supprimée du trousseau de clés du système. La transcription et les résumés par Mistral ne fonctionneront plus tant que vous ne l’aurez pas saisie à nouveau.',
    },
    en: {
      'login.checking': 'Checking your session…',
      'tour.setupAzureBody': 'Paste your Azure Speech key and region. They are stored in the system keyring, not in the app.',
      'tour.setupMistralBody': 'Paste your Mistral key. It is stored in the system keyring, not in the app.',
      'tour.devicesBody': 'Your voice comes from the microphone, the other participants from the audio output (headset or speakers). By default, the system devices are used.',
      'record.deviceDefault': 'System default ({name})',
      'record.deviceDefaultUnknown': 'System default',
      'record.deviceMissing': '“{name}” is not connected: the system default device will be used.',
      'settings.startupDisabledByUser': 'Launch at startup was turned off in the system settings: turn SealedScribe back on in the startup applications.',
      'settings.launchAtStartup': 'Start SealedScribe when you log in',
      'settings.keysHelp': 'Stored in the system keyring (Secret Service). The app never displays them again.',
      'settings.removeAiKeysDescription': 'The endpoint, key and model for AI summaries will be removed from the system keyring. Summaries will stop working until you enter them again.',
      'settings.removeSpeechKeysDescription': 'The Azure Speech key and region will be removed from the system keyring. Azure transcription will stop working until you enter them again. Local transcription is not affected.',
      'settings.mistralKeyHelp': 'One key for both transcription and summary, created on console.mistral.ai. Stored in the system keyring: the app never displays it again.',
      'settings.removeMistralKeyDescription': 'The Mistral AI key will be removed from the system keyring. Transcription and summaries with Mistral will stop working until you enter it again.',
    },
  },
  macos: {
    fr: {
      'login.checking': 'Vérification de votre session…',
      'tour.setupAzureBody': 'Collez votre clé et votre région Azure Speech. Elles sont rangées dans le trousseau de macOS, pas dans l’app.',
      'tour.setupMistralBody': 'Collez votre clé Mistral. Elle est rangée dans le trousseau de macOS, pas dans l’app.',
      'tour.devicesBody': 'Votre voix est captée par le micro, celle des autres participants sur la sortie audio (casque ou haut-parleurs). Par défaut, ce sont ceux de macOS.',
      'record.deviceDefault': 'Par défaut de macOS ({name})',
      'record.deviceDefaultUnknown': 'Par défaut de macOS',
      'record.deviceMissing': '« {name} » n’est pas branché : le périphérique par défaut de macOS sera utilisé.',
      'settings.startupDisabledByUser': 'Le lancement au démarrage a été coupé dans les réglages de macOS : réactivez SealedScribe dans Réglages Système > Général > Ouverture.',
      'settings.launchAtStartup': 'Lancer SealedScribe à l’ouverture de session',
      'settings.keysHelp': 'Stockées dans le trousseau de macOS. L’application ne les réaffiche jamais.',
      'settings.removeAiKeysDescription': 'Le point de terminaison, la clé et le modèle des résumés IA seront supprimés du trousseau de macOS. Les résumés ne fonctionneront plus tant que vous ne les aurez pas saisis à nouveau.',
      'settings.removeSpeechKeysDescription': 'La clé et la région Azure Speech seront supprimées du trousseau de macOS. La transcription Azure ne fonctionnera plus tant que vous ne les aurez pas saisies à nouveau. La transcription locale n’est pas concernée.',
      'settings.mistralKeyHelp': 'Une seule clé pour la transcription et le résumé, à créer sur console.mistral.ai. Stockée dans le trousseau de macOS : l’application ne la réaffiche jamais.',
      'settings.removeMistralKeyDescription': 'La clé Mistral AI sera supprimée du trousseau de macOS. La transcription et les résumés par Mistral ne fonctionneront plus tant que vous ne l’aurez pas saisie à nouveau.',
    },
    en: {
      'login.checking': 'Checking your session…',
      'tour.setupAzureBody': 'Paste your Azure Speech key and region. They are stored in the macOS Keychain, not in the app.',
      'tour.setupMistralBody': 'Paste your Mistral key. It is stored in the macOS Keychain, not in the app.',
      'tour.devicesBody': 'Your voice comes from the microphone, the other participants from the audio output (headset or speakers). By default, the macOS devices are used.',
      'record.deviceDefault': 'macOS default ({name})',
      'record.deviceDefaultUnknown': 'macOS default',
      'record.deviceMissing': '“{name}” is not connected: the macOS default device will be used.',
      'settings.startupDisabledByUser': 'Launch at startup was turned off in macOS settings: turn SealedScribe back on in System Settings > General > Login Items.',
      'settings.launchAtStartup': 'Start SealedScribe when you log in',
      'settings.keysHelp': 'Stored in the macOS Keychain. The app never displays them again.',
      'settings.removeAiKeysDescription': 'The endpoint, key and model for AI summaries will be removed from the macOS Keychain. Summaries will stop working until you enter them again.',
      'settings.removeSpeechKeysDescription': 'The Azure Speech key and region will be removed from the macOS Keychain. Azure transcription will stop working until you enter them again. Local transcription is not affected.',
      'settings.mistralKeyHelp': 'One key for both transcription and summary, created on console.mistral.ai. Stored in the macOS Keychain: the app never displays it again.',
      'settings.removeMistralKeyDescription': 'The Mistral AI key will be removed from the macOS Keychain. Transcription and summaries with Mistral will stop working until you enter it again.',
    },
  },
};

/** Version propre au système d'un texte, s'il en a une. */
export function platformOverride(platform: Platform, locale: 'fr' | 'en', key: MessageKey): string | undefined {
  return platform === 'windows' ? undefined : OVERRIDES[platform][locale][key];
}

/** Toutes les versions propres à un système, pour les tests. */
export const PLATFORM_OVERRIDES = OVERRIDES;
