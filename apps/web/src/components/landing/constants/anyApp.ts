export type Card = {
  app: string;
  task: string;
  preview: 'sheet' | 'code' | 'canvas' | 'doc' | 'mail' | 'term' | 'browser' | 'files';
};

export const TABS: Record<string, Card[]> = {
  Productivity: [
    {
      app: 'LibreOffice Calc',
      task: 'Sort the March sheet by revenue and add a total row.',
      preview: 'sheet',
    },
    {
      app: 'Thunderbird',
      task: 'Reply to the landlord and attach the signed lease.',
      preview: 'mail',
    },
    { app: 'Files', task: 'Rename these 40 photos by the date they were taken.', preview: 'files' },
    {
      app: 'Firefox',
      task: 'Find a 2-bedroom flat under ₹30k near the metro.',
      preview: 'browser',
    },
  ],
  Engineering: [
    { app: 'VS Code', task: 'Open the failing test and step into the debugger.', preview: 'code' },
    {
      app: 'Terminal',
      task: 'Clean the build folder and rerun the release script.',
      preview: 'term',
    },
    {
      app: 'Firefox',
      task: 'File this stack trace as an issue with repro steps.',
      preview: 'browser',
    },
    {
      app: 'Files',
      task: 'Zip the logs from today and put them on the Desktop.',
      preview: 'files',
    },
  ],
  Design: [
    { app: 'GIMP', task: 'Remove the background and export a 512px PNG.', preview: 'canvas' },
    {
      app: 'Inkscape',
      task: 'Align these icons to a grid and space them evenly.',
      preview: 'canvas',
    },
    {
      app: 'Krita',
      task: 'Show me how to use layer masks — circle where to click.',
      preview: 'canvas',
    },
    { app: 'Files', task: 'Convert every SVG in this folder to WebP.', preview: 'files' },
  ],
  Writing: [
    {
      app: 'LibreOffice Writer',
      task: 'Make all headings bold and add a table of contents.',
      preview: 'doc',
    },
    {
      app: 'Notes',
      task: 'Turn my meeting notes into a checklist of action items.',
      preview: 'doc',
    },
    {
      app: 'Thunderbird',
      task: 'Draft a polite follow-up to everyone who didn’t reply.',
      preview: 'mail',
    },
    {
      app: 'Obsidian',
      task: 'Link every note that mentions “pricing” to this one.',
      preview: 'doc',
    },
  ],
};
