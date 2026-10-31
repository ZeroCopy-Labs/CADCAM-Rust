// Issuer-only signing code. This file and private keys are never part of the client package.
using System;
using System.Security.Cryptography;

public static class IssuerCrypto
{
    public static string[] Create(string password)
    {
        if (String.IsNullOrWhiteSpace(password) || password.Length < 12)
            throw new ArgumentException("密钥密码至少需要 12 个字符。");
        using (RSA rsa = RSA.Create(3072))
        {
            var encryption = new PbeParameters(PbeEncryptionAlgorithm.Aes256Cbc,
                HashAlgorithmName.SHA256, 200000);
            return new[] { rsa.ExportEncryptedPkcs8PrivateKeyPem(password, encryption),
                rsa.ExportSubjectPublicKeyInfoPem() };
        }
    }

    private static RSA Open(string encryptedPem, string password)
    {
        RSA rsa = RSA.Create();
        try
        {
            rsa.ImportFromEncryptedPem(encryptedPem, password);
            var key = rsa.ExportParameters(false);
            if ((rsa.KeySize != 3072 && rsa.KeySize != 4096)
                || key.Exponent.Length != 3 || key.Exponent[0] != 1
                || key.Exponent[1] != 0 || key.Exponent[2] != 1)
                throw new ArgumentException("需要 RSA 3072/4096 位、指数 65537 的签发密钥。");
            return rsa;
        }
        catch
        {
            rsa.Dispose();
            throw;
        }
    }

    public static string PublicKey(string encryptedPem, string password)
    {
        using (RSA rsa = Open(encryptedPem, password))
            return rsa.ExportSubjectPublicKeyInfoPem();
    }

    public static string KeyId(string encryptedPem, string password)
    {
        using (RSA rsa = Open(encryptedPem, password))
            return Convert.ToHexString(SHA256.HashData(rsa.ExportSubjectPublicKeyInfo())).ToLowerInvariant();
    }

    public static string PublicKeyId(string publicPem)
    {
        using (RSA rsa = RSA.Create())
        {
            rsa.ImportFromPem(publicPem);
            return Convert.ToHexString(SHA256.HashData(rsa.ExportSubjectPublicKeyInfo())).ToLowerInvariant();
        }
    }

    public static bool Verify(string publicPem, byte[] payload, string signature)
    {
        using (RSA rsa = RSA.Create())
        {
            rsa.ImportFromPem(publicPem);
            return rsa.VerifyData(payload, Convert.FromBase64String(signature),
                HashAlgorithmName.SHA256, RSASignaturePadding.Pss);
        }
    }

    public static string Sign(string encryptedPem, string password, byte[] payload)
    {
        using (RSA rsa = Open(encryptedPem, password))
        {
            byte[] signature = rsa.SignData(payload, HashAlgorithmName.SHA256, RSASignaturePadding.Pss);
            if (!rsa.VerifyData(payload, signature, HashAlgorithmName.SHA256, RSASignaturePadding.Pss))
                throw new CryptographicException("签名自校验失败。");
            return Convert.ToBase64String(signature);
        }
    }
}
