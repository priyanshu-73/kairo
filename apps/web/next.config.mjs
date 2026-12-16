/** @type {import('next').NextConfig} */
const nextConfig = {
  reactStrictMode: true,
  // Workspace packages ship TypeScript source; let Next compile them.
  transpilePackages: ['@kairo/ui-kit', '@kairo/api-client'],
};

export default nextConfig;
